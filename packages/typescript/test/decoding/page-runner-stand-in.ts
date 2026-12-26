/** A stand-in for the file a pool without workers loads by URL (`decoder.page.js`): it answers each task started
 * with the task's own input as its words, and keeps the messages it got */
import type { TaskReply, TaskRequest } from '../../src/decoding/tasks.ts';

export const messages: TaskRequest[] = [];

export const handleMessage = (message: TaskRequest, reply: (message: TaskReply) => void): void => {
  messages.push(message);
  if (message.type !== 'start' || !('input' in message)) return;
  reply({ type: 'result', id: message.id, task: 'pointCloud', words: new BigUint64Array(message.input.buffer) });
};
