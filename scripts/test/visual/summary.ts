/**
 * A Playwright reporter printing, after the list of tests, what to do with the run: the failed cases and why, where
 * their pictures are, the command to rewrite their baselines if the change was meant, the warnings that do not fail,
 * and how to open the HTML report. In GitHub Actions, the requests without fixture become warnings on the run's
 * summary (fixtures to record if they keep coming back).
 */
import { relative } from 'node:path';
import type { FullResult, Reporter, TestCase, TestResult } from '@playwright/test/reporter';
import { duration } from '../../shared/stats.ts';
import { report, root } from './options.ts';

interface Ended {
  name: string;
  status: TestResult['status'];
  /** The first line of its error */
  why: string;
  /** Its annotations by type */
  notes: { type: string; description?: string }[];
  /** The folder of its pictures */
  folder?: string;
}

const note = (ended: Ended, type: string) => ended.notes.filter((n) => n.type === type).map((n) => n.description ?? '');

export default class Summary implements Reporter {
  private ended: Ended[] = [];

  printsToStdio() {
    return false;
  }

  onTestEnd(test: TestCase, result: TestResult) {
    const picture = result.attachments.find((a) => a.path);

    this.ended.push({
      name: test.title,
      status: result.status,
      why: ((result.error?.message ?? '').split('\n')[0] ?? '').replace(/^Error: /, ''),
      notes: result.annotations,
      ...(picture?.path ? { folder: relative(root, picture.path).replace(/(\/attachments)?\/[^/]+$/, '') } : {}),
    });
  }

  onEnd(result: FullResult) {
    // Nothing run (`--list`): nothing to say
    if (this.ended.length === 0) return;

    const failed = this.ended
      .filter((e) => e.status === 'failed' || e.status === 'timedOut')
      .sort((a, b) => a.name.localeCompare(b.name));
    const warned = this.ended.filter((e) => note(e, 'warning').length);
    const count = (status: TestResult['status']) => this.ended.filter((e) => e.status === status).length;
    const examples = [...new Set(failed.map((e) => e.name.split('.')[0]))];
    const updates = this.ended.flatMap((e) => note(e, 'update'));
    const written = updates.filter((u) => u === 'baseline written').length;
    // With --update the passed cases were drawn, not compared
    const passed = updates.length
      ? `${written} baselines written, ${updates.length - written} versions drawn`
      : `${count('passed')} alike`;
    const lines = [
      '',
      `Visual tests: ${passed}, ${failed.length} failed, ${count('skipped')} skipped, in ${duration(result.duration / 1000)}`,
      ...failed.flatMap((e) => [
        `  ✗ ${e.name}: ${e.why}`,
        ...(e.folder ? [`      pictures: ${e.folder}/ (-expected, -actual, -diff: red, the pixels apart)`] : []),
      ]),
      ...(examples.length ? [`  meant to change? bun run test:visual ${examples.join(' ')} --update`] : []),
      ...warned.map((e) => `  ! ${e.name}: ${note(e, 'warning').join('; ')}`),
      ...(process.env.CI ? [] : [`  the report: bunx playwright show-report ${relative(root, report)}`]),
    ];

    console.log(lines.join('\n'));
    if (process.env.GITHUB_ACTIONS) {
      this.ended.forEach((e) => {
        note(e, 'without fixture').forEach((urls) => {
          console.log(`::warning title=${e.name}: requests without fixture::${urls}`);
        });
      });
    }
  }
}
