const ports = new Set();
const events = new EventSource('/api/events');
function broadcast(value) { for (const port of ports) { try { port.postMessage(value); } catch { ports.delete(port); } } }
events.addEventListener('job', event => broadcast({type: 'job', ...JSON.parse(event.data)}));
events.addEventListener('sync', () => broadcast({type: 'sync'}));
events.onopen = () => broadcast({type: 'online'});
events.onerror = () => broadcast({type: 'offline'});
self.onconnect = event => {
  const port = event.ports[0]; ports.add(port); port.start();
  port.onmessage = event => { if (event.data === 'close') { ports.delete(port); port.close(); } };
  port.postMessage({type: 'sync'});
  port.postMessage({type: events.readyState === EventSource.OPEN ? 'online' : 'offline'});
};
