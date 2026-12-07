import { describe, expect, it } from 'vitest';
import { offers, passed, verdictText } from '../src/app/sshtest';
import type { OfferedKey, SshTest } from '../src/ipc/types';

const key = (name: string, fingerprint: string, agent = false): OfferedKey => ({
  name,
  kind: 'ED25519',
  fingerprint,
  agent,
  token: false,
});

function tested(over: Partial<SshTest>): SshTest {
  return {
    remote: 'origin',
    url: 'git@example.org:team/project.git',
    command: 'ssh',
    connections: [],
    verdict: { kind: 'refused' },
    detail: '',
    ...over,
  };
}

describe('a test’s result', () => {
  it('lists every key offered, in order, marking the one that signed in', () => {
    const carol = key('carol', 'SHA256:c', true);
    const bob = key('bob', 'SHA256:b', true);
    const result = tested({
      connections: [
        {
          host: 'example.org',
          port: 22,
          user: 'git',
          command: "git-upload-pack 'team/project.git'",
          jumpTo: null,
          offered: [carol, bob],
          outcome: { kind: 'signedIn', key: bob },
        },
      ],
      verdict: { kind: 'reads', head: 'main' },
    });
    expect(offers(result)).toEqual([
      { name: 'carol', detail: 'ED25519 SHA256:c', agent: true, accepted: false },
      { name: 'bob', detail: 'ED25519 SHA256:b', agent: true, accepted: true },
    ]);
    expect(passed(result.verdict)).toBe(true);
    expect(verdictText(result.verdict)).toBe('Signs in and can read it; HEAD is main');
  });

  it('marks nothing when every key was refused', () => {
    const carol = key('/keys/carol', 'SHA256:c');
    const result = tested({
      connections: [
        {
          host: 'example.org',
          port: 22,
          user: 'git',
          command: null,
          jumpTo: null,
          offered: [carol],
          outcome: { kind: 'refused' },
        },
      ],
    });
    expect(offers(result).map((o) => o.accepted)).toEqual([false]);
    expect(passed(result.verdict)).toBe(false);
  });

  it('says a file ssh read whole has no fingerprint to show', () => {
    const whole = key('/home/me/.ssh/id_ed25519', '');
    const result = tested({
      connections: [
        {
          host: 'example.org',
          port: 22,
          user: 'git',
          command: null,
          jumpTo: null,
          offered: [whole],
          outcome: { kind: 'refused' },
        },
      ],
    });
    expect(offers(result)[0]?.detail).toBe('');
  });

  it('names the wrong account for what it is', () => {
    expect(verdictText({ kind: 'cannotRead' })).toContain('cannot read this repository');
    // Let in and then left waiting says nothing against the key.
    expect(verdictText({ kind: 'stalled' })).toBe('Signs in, then the server stopped answering');
    expect(verdictText({ kind: 'reads', head: null })).toBe('Signs in and can read it');
  });
});
