// dsbot-relay: self-hosted DS Bot phone-link relay (/v1/link).
//
// Forwards end-to-end encrypted envelopes between a computer and its paired
// phones. The relay never sees plaintext: pairing and the Noise IK handshake
// are enforced by the computer, not here. Wire-compatible with DS Bot
// link.js protocol v1 (control frames {v,id,type,timestamp,payload}).
//
// Auth: with RELAY_SECRET set, the only accepted endpoint is
//   wss://<host>/<RELAY_SECRET>/v1/link
// The URL travels to both sides inside the pairing URI, so the phone app needs
// no extra headers (it cannot send any). /health stays open for monitoring.
import http from 'node:http';
import crypto from 'node:crypto';
import { WebSocketServer } from 'ws';

const PORT = Number(process.env.RELAY_PORT || 8101);
const SECRET = (process.env.RELAY_SECRET || '').trim();
const LINK_PATH = '/v1/link';
const PROTOCOL_VERSION = 1;
const RELAY_CAPABILITY = 'transport.relay';
const MAX_CONTROL_FRAME_BYTES = 64 * 1024;
const MAX_RELAY_FRAME_BYTES = 1024 * 1024;
const PING_MS = 25_000;
const SILENCE_MS = 90_000;
const MAX_FRAMES_PER_SEC = 600;
const MAX_PER_IP = 8;

const log = (msg, extra) => console.log(JSON.stringify({ ts: new Date().toISOString(), msg, ...extra }));
const rid = (n = 16) => crypto.randomBytes(n).toString('hex');
const frame = (type, payload) => JSON.stringify({ v: PROTOCOL_VERSION, id: rid(8), type, timestamp: Date.now(), payload });

const devices = new Map();      // deviceId -> ws
const connections = new Map();  // connectionId -> { host, phone }
const pending = new Map();      // connectionId -> { host, phone, ... }
const perIp = new Map();        // ip -> count

const acceptedPath = SECRET ? `/${SECRET}${LINK_PATH}` : LINK_PATH;

function send(ws, type, payload) {
  if (ws.readyState !== 1) return false;
  try { ws.send(frame(type, payload)); return true; } catch { return false; }
}

function parseFrame(raw) {
  let f;
  try { f = JSON.parse(String(raw)); } catch { throw new Error('bad json'); }
  if (!f || f.v !== PROTOCOL_VERSION || typeof f.id !== 'string' || !f.id ||
      typeof f.type !== 'string' || typeof f.timestamp !== 'number' ||
      typeof f.payload !== 'object' || f.payload === null) throw new Error('bad envelope');
  return f;
}

function peerOf(cid, ws) {
  const c = connections.get(cid);
  if (!c) return null;
  if (c.host === ws) return c.phone;
  if (c.phone === ws) return c.host;
  return undefined;
}

function dropConnectionsOf(ws, code = 'PEER_GONE') {
  for (const [cid, c] of [...connections]) {
    if (c.host !== ws && c.phone !== ws) continue;
    connections.delete(cid);
    send(c.host === ws ? c.phone : c.host, 'error', { connectionId: cid, code, message: code });
  }
  for (const [cid, p] of [...pending]) {
    if (p.host !== ws && p.phone !== ws) continue;
    pending.delete(cid);
    const peer = p.host === ws ? p.phone : p.host;
    if (peer) send(peer, 'error', { connectionId: cid, code, message: code });
  }
}

function handleHello(ws, p) {
  if (!Array.isArray(p.protocols) || !p.protocols.includes(PROTOCOL_VERSION)) { ws.close(4400, 'protocol'); return false; }
  if (typeof p.deviceId !== 'string' || !p.deviceId) { ws.close(4400, 'device'); return false; }
  ws.deviceId = p.deviceId;
  ws.role = p.role === 'host' ? 'host' : 'client';
  ws.identityKey = p.identityKey;
  const prev = devices.get(p.deviceId);
  if (prev && prev !== ws) { try { prev.close(4401, 'replaced'); } catch {} }
  devices.set(p.deviceId, ws);
  send(ws, 'hello.ack', {
    protocol: PROTOCOL_VERSION,
    capabilities: [RELAY_CAPABILITY],
    maxControlFrameBytes: MAX_CONTROL_FRAME_BYTES,
    maxRelayFrameBytes: MAX_RELAY_FRAME_BYTES,
  });
  log('hello', { role: ws.role, device: p.deviceId.slice(0, 12) });
  return true;
}

function handleConnectRequest(ws, p) {
  const host = devices.get(p.hostDeviceId);
  const cid = rid(12);
  if (!host || host.readyState !== 1 || host.role !== 'host') {
    send(ws, 'connect.rejected', { connectionId: cid, code: 'HOST_OFFLINE', message: 'HOST_OFFLINE' });
    return;
  }
  pending.set(cid, { host, phone: ws });
  send(host, 'connect.incoming', { connectionId: cid, clientDeviceId: ws.deviceId, clientIdentityKey: ws.identityKey });
}

const server = http.createServer((req, res) => {
  const path = (req.url || '/').split('?')[0];
  if (path === '/health') { res.writeHead(200, { 'content-type': 'text/plain' }); res.end('relay-ok\n'); return; }
  res.writeHead(404); res.end();
});

const wss = new WebSocketServer({ noServer: true, maxPayload: 2 * 1024 * 1024 });

server.on('upgrade', (req, socket, head) => {
  const path = (req.url || '').split('?')[0];
  if (path !== acceptedPath) {
    log('upgrade rejected', { path: path.slice(0, 40) });
    socket.write('HTTP/1.1 404 Not Found\r\n\r\n');
    socket.destroy();
    return;
  }
  const ip = req.socket.remoteAddress || 'unknown';
  const n = perIp.get(ip) ?? 0;
  if (n >= MAX_PER_IP) {
    log('upgrade rejected', { ip, reason: 'too many connections' });
    socket.write('HTTP/1.1 429 Too Many Requests\r\n\r\n');
    socket.destroy();
    return;
  }
  perIp.set(ip, n + 1);
  wss.handleUpgrade(req, socket, head, (ws) => { ws.ip = ip; wss.emit('connection', ws, req); });
});

wss.on('connection', (ws) => {
  ws.accepted = false;
  ws.hits = [];
  ws.lastHeard = Date.now();
  const pinger = setInterval(() => {
    if (ws.readyState !== 1) { clearInterval(pinger); return; }
    if (Date.now() - ws.lastHeard > SILENCE_MS) { try { ws.close(4408, 'silent'); } catch {} return; }
    send(ws, 'ping', { t: Date.now() });
  }, PING_MS);
  ws.on('close', () => {
    clearInterval(pinger);
    const n = (perIp.get(ws.ip) ?? 1) - 1;
    if (n <= 0) perIp.delete(ws.ip); else perIp.set(ws.ip, n);
    if (ws.deviceId && devices.get(ws.deviceId) === ws) devices.delete(ws.deviceId);
    dropConnectionsOf(ws);
  });
  ws.on('message', (raw) => {
    ws.lastHeard = Date.now();
    const now = Date.now();
    ws.hits = ws.hits.filter((t) => now - t < 1000);
    ws.hits.push(now);
    if (ws.hits.length > MAX_FRAMES_PER_SEC) { try { ws.close(4409, 'rate'); } catch {} return; }
    let f, text;
    try {
      text = typeof raw === 'string' ? raw : Buffer.from(raw).toString('utf8');
      if (Buffer.byteLength(text) > MAX_RELAY_FRAME_BYTES) throw new Error('too big');
      f = parseFrame(text);
    } catch { try { ws.close(4400, 'frame'); } catch {} return; }
    const p = f.payload;
    try {
      switch (f.type) {
        case 'hello': ws.accepted = handleHello(ws, p); break;
        case 'ping': send(ws, 'pong', p); break;
        case 'pong': break;
        case 'connect.request':
          if (!ws.accepted) throw new Error('no hello');
          handleConnectRequest(ws, p);
          break;
        case 'connect.accepted': {
          if (!ws.accepted) throw new Error('no hello');
          const pend = pending.get(p.connectionId);
          if (!pend || pend.host !== ws) break;
          pending.delete(p.connectionId);
          connections.set(p.connectionId, { host: pend.host, phone: pend.phone });
          send(pend.phone, 'connect.accepted', { connectionId: p.connectionId });
          log('connected', { cid: p.connectionId.slice(0, 8) });
          break;
        }
        case 'connect.rejected': {
          if (!ws.accepted) throw new Error('no hello');
          const pend = pending.get(p.connectionId);
          if (!pend || pend.host !== ws) break;
          pending.delete(p.connectionId);
          send(pend.phone, 'connect.rejected', {
            connectionId: p.connectionId,
            code: p.code || 'HOST_REJECTED',
            message: p.message || p.code || 'HOST_REJECTED',
          });
          break;
        }
        case 'relay':
        case 'secure.handshake': {
          if (!ws.accepted) throw new Error('no hello');
          const peer = peerOf(p.connectionId, ws);
          if (peer === null) break;
          if (peer === undefined) { send(ws, 'error', { connectionId: p.connectionId, code: 'FORBIDDEN', message: 'FORBIDDEN' }); break; }
          if (peer.readyState !== 1) { send(ws, 'error', { connectionId: p.connectionId, code: 'PEER_GONE', message: 'PEER_GONE' }); break; }
          // Forward the original text frame: the DS Bot host rejects non-text control frames.
          try { peer.send(text); } catch {}
          break;
        }
        case 'error': {
          if (!ws.accepted) throw new Error('no hello');
          const peer = peerOf(p.connectionId, ws);
          if (peer && peer.readyState === 1) send(peer, 'error', { connectionId: p.connectionId, code: p.code || 'PEER', message: p.message || '' });
          connections.delete(p.connectionId);
          pending.delete(p.connectionId);
          break;
        }
        default: break;
      }
    } catch { try { ws.close(4400, 'bad'); } catch {} }
  });
});

server.listen(PORT, '0.0.0.0', () => log('relay listening', { port: PORT, secret: SECRET ? 'required' : 'none' }));
