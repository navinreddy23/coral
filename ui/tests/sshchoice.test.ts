import { describe, expect, it } from 'vitest';
import { choiceOf } from '../src/app/sshchoice';

const local = (over: Partial<{ privateKey: string | null; useAgent: boolean }> = {}) => ({
  privateKey: null,
  useAgent: false,
  publicKey: null,
  credentialHelper: null,
  ...over,
});

describe('the repository level’s three choices', () => {
  it('reads back what was saved', () => {
    expect(choiceOf(local())).toBe('inherit');
    expect(choiceOf(local({ useAgent: true }))).toBe('agent');
    expect(choiceOf(local({ privateKey: '/keys/here' }))).toBe('key');
    // The agent wins over a key named beside it, as it does when it is written.
    expect(choiceOf(local({ useAgent: true, privateKey: '/keys/here' }))).toBe('agent');
    expect(choiceOf(local({ privateKey: '' }))).toBe('inherit');
  });
});
