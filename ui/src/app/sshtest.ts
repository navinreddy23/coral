import type { SshTest, SshVerdict } from '../ipc/types';

/** One key a test's ssh offered, for the list under its result. */
export type Offer = { name: string; detail: string; agent: boolean; accepted: boolean };

/** Every key offered, in the order ssh offered them, with the one that signed in marked. */
export function offers(test: SshTest): Offer[] {
  return test.connections.flatMap((connection) => {
    const signed = connection.outcome.kind === 'signedIn' ? connection.outcome.key : null;
    return connection.offered.map((key) => ({
      name: key.name,
      detail: key.fingerprint === '' ? '' : `${key.kind} ${key.fingerprint}`,
      agent: key.agent,
      accepted:
        signed !== null && signed.name === key.name && signed.fingerprint === key.fingerprint,
    }));
  });
}

export function passed(verdict: SshVerdict): boolean {
  return verdict.kind === 'reads';
}

export function verdictText(verdict: SshVerdict): string {
  switch (verdict.kind) {
    case 'reads':
      return verdict.head === null
        ? 'Signs in and can read it'
        : `Signs in and can read it; HEAD is ${verdict.head}`;
    case 'cannotRead':
      return 'Signs in, but as an account that cannot read this repository';
    case 'refused':
      return 'The server refused every key offered';
    case 'couldNotSign':
      return 'The server would take the key, but ssh could not sign with it: the agent refused it, or it needs its passphrase';
    case 'noConnection':
      return 'Could not connect';
    case 'failed':
      return 'Failed, through a program that does not say which key it offered';
    case 'stalled':
      return 'Signs in, then the server stopped answering';
    case 'unanswered':
      return 'Offered a key, and the server had not answered it when ssh was stopped';
    case 'stillSigning':
      return 'The server would take the key, and ssh was still signing with it when stopped: a security key or token waiting for a touch or its PIN, or an agent asking for a confirmation';
    case 'notSsh':
      return 'Not reached over ssh';
  }
}
