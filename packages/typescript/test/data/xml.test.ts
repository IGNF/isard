import { describe, expect, test } from 'bun:test';
import { child, childText, descendants, parseXml } from '../../src/data/xml.ts';

describe('parseXml', () => {
  test('elements, attributes, text; prefixes dropped; comments, CDATA, entities, a DOCTYPE', () => {
    const root = parseXml(`<?xml version="1.0" encoding="UTF-8"?>
      <!DOCTYPE doc [ <!ENTITY e "x"> ]>
      <!-- a comment with <tags> -->
      <a:doc xmlns:a="urn:a" x:id='1 &amp; 2' b="&#x3c;&#62;"><item>A &lt;b&gt; &quot;c&quot; &#233;</item>
        <empty/><item><![CDATA[<raw> & ]]>tail</item><b:item>third</b:item>
      </a:doc>`);

    expect(root.name).toBe('doc');
    expect(root.attributes).toEqual({ a: 'urn:a', id: '1 & 2', b: '<>' });
    expect(descendants(root, 'item').map((i) => i.text)).toEqual(['A <b> "c" é', '<raw> & tail', 'third']);
    expect(child(root, 'empty')?.children).toEqual([]);
    expect(childText(root, 'missing')).toBeUndefined();
  });

  test('lenient: a stray closing tag ignored, an unclosed element ended by its parent, unknown entities kept', () => {
    const root = parseXml('<r><a><b>1</b></c></a><d>&nbsp;<</d><e>2</r>');

    expect(root.children.map((c) => c.name)).toEqual(['a', 'd', 'e']);
    expect(childText(root, 'd')).toBe('&nbsp;<');
    expect(childText(root, 'e')).toBe('2');
    expect(() => parseXml('no element')).toThrow();
  });
});
