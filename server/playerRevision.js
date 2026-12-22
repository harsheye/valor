import {execFile} from 'node:child_process';
import {promisify} from 'node:util';

const currentCommit='146a63f0bf3db2c2de04c5f38b91fd9360639e44';
let lastCheck;
let pending;

// The development workspace is a selective merge. Do not run the production
// self-updater here because it also replaces the admin application.
async function check() {
  const {stdout}=await promisify(execFile)('git',[
    'ls-remote','--exit-code','https://github.com/harsheye/valor.git','refs/heads/extension'
  ],{timeout:12000,env:{...process.env,GIT_TERMINAL_PROMPT:'0'}});
  const latestCommit=stdout.split(/\s/)[0];
  if (!/^[0-9a-f]{40}$/.test(latestCommit)) throw Error('No branch revision');
  lastCheck={latestCommit,latestCommitShort:latestCommit.slice(0,7),lastCheckedAt:Date.now(),updateAvailable:latestCommit!==currentCommit};
}

export async function playerRevision(refresh) {
  if (refresh && (!lastCheck || Date.now()-lastCheck.lastCheckedAt>30000)) {
    pending ??= check().finally(()=>{pending=undefined});
    await pending;
  }
  return {branch:'extension',currentCommit,currentCommitShort:currentCommit.slice(0,7),...lastCheck};
}
