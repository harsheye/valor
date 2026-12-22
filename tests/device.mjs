import assert from 'node:assert/strict';
import {identifyBrowser} from '../analyticsTracker.js';
import {DatabaseSync} from 'node:sqlite';
import {DataStore} from '../dataStore.js';
import {initializeAudience} from '../server/realtime/audience.js';

const db=new DatabaseSync(':memory:');
const store=new DataStore({sqliteDb:db});
store.devProfiles=new Map();
store.proxyConfig={location:false};
initializeAudience(db);
await store.ensureTables();
let cookie;
const res={setHeader:(_,v)=>{cookie=v.split(';')[0]}};
const ua='Mozilla/5.0 (Windows NT 10.0) Chrome/122.0';
const client=(ip,seed,agent=ua)=>identifyBrowser({headers:{cookie:seed,'user-agent':agent},valorIp:ip},res,store);
const first=client('192.0.2.1');
const seed=cookie;
const second=client('192.0.2.1');
assert.notEqual(first.deviceId,second.deviceId);
assert.notEqual(first.sessionId,second.sessionId);
assert.equal(first.deviceId,client('192.0.2.2',seed,ua.replace('122','123')).deviceId);
assert.notEqual(first.deviceId,client('192.0.2.1',seed,ua.replace('Chrome','Firefox')).deviceId);
for(const [who,ip] of [[first,'192.0.2.1'],[second,'192.0.2.1'],[first,'192.0.2.2']]){
 await store.recordRequest({...who,ip,userAgent:ua,browser:'Chrome',os:'Windows',device:'Desktop',method:'GET',statusCode:200,path:'/',latencyMs:2});
}
const {devices}=await store.getVisitorDevices({adminDeviceId:first.deviceId});
assert.equal(devices.length,2);
assert.deepEqual(devices.filter(d=>d.isMyDevice).map(d=>d.deviceId),[first.deviceId]);
assert.deepEqual((await store.getDeviceDetail(first.deviceId)).device.ips,['192.0.2.1','192.0.2.2']);
assert.equal((await store.getVisitorDevices({search:'192.0.2.1'})).devices.length,2);
assert.equal(db.prepare('SELECT ip FROM analytics_sessions WHERE session_id=?').get(first.sessionId).ip,'192.0.2.2');
db.close();
console.log('Separate browsers, shared IP, address changes and version updates passed');
