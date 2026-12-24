import { tellKindle } from './messages.ts';
import { syncKindle } from './sync.ts';

/** A page nobody sees. Chrome's worker cannot parse HTML, and Chrome ends it before a long sync is done. */
async function read() {
  const reading = await tellKindle({ kindle: 'ready' });
  if (!reading) return;
  const { id, job } = reading;
  const outcome = await syncKindle(job, (progress) => void tellKindle({ kindle: 'progress', id, progress }));
  await tellKindle({ kindle: 'done', id, outcome });
}

void read();
