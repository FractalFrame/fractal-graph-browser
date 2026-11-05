let csrf = '';
export async function bootstrap() {
  const response = await fetch('/api/bootstrap', {credentials: 'same-origin', cache: 'no-store'});
  if (!response.ok) throw new Error('Unable to connect to the local application.');
  const value = await response.json();
  csrf = value.csrf;
  return value;
}
export async function api(path, body, method = body === undefined ? 'GET' : 'POST', retry = true) {
  const response = await fetch(path, {
    method, credentials: 'same-origin', cache: 'no-store',
    headers: {'Content-Type': 'application/json', 'X-FGB-CSRF': csrf},
    ...(body !== undefined ? {body: JSON.stringify(body)} : {}),
  });
  if (response.status === 204) return null;
  const value = await response.json().catch(() => null);
  if (!response.ok) {
    if (retry && value?.error?.code === 'session_required') { await bootstrap(); return api(path, body, method, false); }
    const error = new Error(value?.error?.message || `Request failed (${response.status}). Check the supplied fields.`);
    error.code = value?.error?.code;
    throw error;
  }
  return value;
}
export function saveJSON(value, name = 'graph-results.json') {
  const url = URL.createObjectURL(new Blob([JSON.stringify(value, null, 2)], {type: 'application/json'}));
  const link = document.createElement('a'); link.href = url; link.download = name; link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
