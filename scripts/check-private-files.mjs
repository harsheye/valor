import {execFileSync} from 'node:child_process';
import {strict as assert} from 'node:assert';

function privatePath(file) {
  return file.split('/').some(part =>
    /^(?:\.valor_data|\.env(?:\..*)?|users\.acl|dump\.rdb|appendonlydir|backups?)$/i.test(part) && !/^\.env\.example$/i.test(part)
    || /\.(?:db|sqlite3?|db3)(?:-(?:wal|shm|journal))?$|\.(?:key|pem|pfx|p12|aof|rdb|dump|sql\.gz)$/i.test(part));
}

for (const name of ['.env', 'app/.env.production','nested/.valor_data/settings.json','config/users.acl','value.db-wal','a/backup/users.json','private.pem']) {
  assert(privatePath(name));
}
for (const name of ['.env.example','src/App.tsx','server/db/migrations/schema.sql']) {
  assert(!privatePath(name));
}

const index = execFileSync('git', ['ls-files','-z'], {encoding:'utf8'}).split('\0');
const blocked = index.filter(privatePath);
if (blocked.length) {
  console.error('Remove runtime data or private files from the Git index before committing:', blocked);
  process.exitCode = 1;
}

// Inspect staged templates, including partially staged commits, without printing values.
for (const file of index.filter(name => /(^|\/)\.env\.example$/i.test(name))) {
  const template = execFileSync('git', ['show', ':' + file], {encoding: 'utf8'});
  if (/^\s*(?:export\s+)?[A-Z0-9_]*(?:PASSWORD|PASS|SECRET|TOKEN|API_KEY|DATABASE_URL|REDIS_URL)\s*=[ \t]*[^\s#]/im.test(template)) {
    console.error('Leave credentials blank in', file);
    process.exitCode = 1;
  }
}
