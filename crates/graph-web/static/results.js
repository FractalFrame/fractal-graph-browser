export const terminal = state => ['completed', 'partial', 'failed', 'cancelled'].includes(state);
export const stateLabel = state => ({queued: 'Queued', running: 'Collecting', auth_required: 'Token needed', completed: 'Complete', partial: 'Partial', failed: 'Failed', cancelled: 'Stopped'})[state] || state;
export function bytes(value) {
  if (value == null) return '—';
  if (!Number.isFinite(value) || value < 0) return '—';
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  let index = 0;
  while (value >= 1024 && index < units.length - 1) { value /= 1024; index++; }
  return `${index ? value.toFixed(value >= 10 ? 1 : 2) : value} ${units[index]}`;
}
export function date(value) {
  if (!value) return '—';
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? '—' : parsed.toLocaleDateString(undefined, {year: 'numeric', month: 'short', day: 'numeric'});
}
export function location(item) {
  try { const url = new URL(item.web_url || item.reference.web_url || ''); return decodeURIComponent(url.pathname).split('/').slice(0, -1).join('/') || url.hostname; }
  catch { return item.reference.drive_id || item.reference.site_id || '—'; }
}
export function summaryText(value) {
  const entities = {amp:'&', lt:'<', gt:'>', quot:'"', apos:"'", nbsp:' '};
  return String(value || '').replace(/<ddd\s*\/?>/gi, '…').replace(/<[^>]*>/g, '')
    .replace(/&(#x[0-9a-f]+|#\d+|amp|lt|gt|quot|apos|nbsp);/gi, (original, entity) => {
      if (entity[0] !== '#') return entities[entity.toLowerCase()] || original;
      const point = entity[1].toLowerCase() === 'x' ? parseInt(entity.slice(2), 16) : Number(entity.slice(1));
      return point > 0 && point <= 0x10ffff && !(point >= 0xd800 && point <= 0xdfff) ? String.fromCodePoint(point) : original;
    }).replace(/\s+/g, ' ').trim();
}
const filterText = new WeakMap();
function textValues(value, output) {
  if (typeof value === 'string' || typeof value === 'number') output.push(String(value));
  else if (Array.isArray(value)) for (const entry of value) textValues(entry, output);
  else if (value && typeof value === 'object') for (const entry of Object.values(value)) textValues(entry, output);
}
export function filterResults(items, rules = []) {
  let remaining = items;
  const steps = [];
  for (const rule of rules) {
    if (!['include', 'exclude'].includes(rule.kind)) throw new Error('Invalid filter rule type.');
    const before = remaining.length, needle = rule.text.trim().toLowerCase();
    if (needle) remaining = remaining.filter(item => {
      if (!filterText.has(item)) {
        const values = [item.name, item.kind, item.web_url, location(item), summaryText(item.summary)];
        textValues(item.reference, values); textValues(item.properties, values);
        filterText.set(item, values.filter(Boolean).join('\n').toLowerCase());
      }
      const matches = filterText.get(item).includes(needle);
      return rule.kind === 'include' ? matches : !matches;
    });
    steps.push({before, after:remaining.length, active:!!needle});
  }
  return {items:remaining, steps};
}
export function browseLocation(item) {
  if (['folder', 'site', 'drive'].includes(item.kind)) return {resource:item.reference, label:item.name, revealKey:null};
  if (item.kind !== 'file') return null;
  const parent = item.parent || {}, captured = !item.remote ? item.properties?.parentReference || {} : {};
  const drive = parent.drive_id || captured.driveId || item.reference?.drive_id;
  if (typeof drive !== 'string' || !drive) return null;
  const id = parent.item_id || captured.id;
  if (typeof id === 'string' && id) return {resource:{...parent, kind:'item', drive_id:drive, item_id:id}, label:'Parent folder', revealKey:item.key};
  const path = typeof captured.path === 'string' && captured.path.match(/^\/(?:drives\/[^/]+|drive)\/root:(.*)$/);
  if (!path) return null;
  let relative = path[1].replace(/^\/+|\/+$/g, '');
  try { relative = decodeURIComponent(relative); } catch { /* Graph will validate a malformed path. */ }
  return {resource:{kind:relative ? 'item' : 'drive', drive_id:drive, ...(relative ? {path:relative} : {}), ...(item.reference?.site_id ? {site_id:item.reference.site_id} : {})}, label:'Parent folder', revealKey:item.key};
}
export function pageItems(items, page, size, sort, direction = 1) {
  const rows = sort ? [...items].sort((a, b) => {
    const left = a[sort], right = b[sort];
    if (sort === 'size') return ((left ?? -1) - (right ?? -1)) * direction;
    return String(left || '').localeCompare(String(right || ''), undefined, {numeric: true}) * direction;
  }) : items;
  return rows.slice(page * size, (page + 1) * size);
}
const referenceKeys = new Set(['kind','site_id','site_url','drive_id','item_id','user_id','list_id','list_item_id','path','web_url']);
const itemKeys = new Set(['key','name','kind','size','modified','web_url','reference','parent','rank','summary','remote','properties']);
const jobKeys = new Set(['id','connection_id','kind','state','completion','message','created_at','updated_at','revision','collected','reported_total','pages','bytes','saved_bytes','files_discovered','files_done','files_failed','files_skipped','errors','output_path','resource','metadata']);
function object(value) { return value && typeof value === 'object' && !Array.isArray(value); }
function keys(value, allowed) { if (!object(value) || Object.keys(value).some(key => !allowed.has(key))) throw new Error('The JSON contains unsupported fields.'); }
function reference(value) {
  keys(value, referenceKeys);
  if (!['site','drive','me','user','item'].includes(value.kind)) throw new Error('Invalid resource reference.');
  for (const [key, field] of Object.entries(value)) {
    if (key !== 'kind' && field != null && (typeof field !== 'string' || field.length > 8192)) throw new Error('Invalid resource ID or path.');
  }
}
function safeData(value, depth = 0) {
  if (depth > 20) throw new Error('The JSON nesting is too deep.');
  if (Array.isArray(value)) { for (const item of value) safeData(item, depth + 1); }
  else if (object(value)) {
    for (const [key, item] of Object.entries(value)) {
      if (/token|authorization|downloadurl|nextlink|__proto__|constructor|prototype/i.test(key)) throw new Error('Result files cannot contain credentials, continuation URLs or executable object fields.');
      safeData(item, depth + 1);
    }
  }
}
export function validateImport(value) {
  keys(value, new Set(['format','schema_version','captured_at','job','items']));
  if (value.format !== 'fractal-graph-browser-results' || value.schema_version !== 1) throw new Error('Unsupported result format. Import a current Fractal Graph Browser export.');
  if (!Number.isFinite(value.captured_at) || !Array.isArray(value.items) || value.items.length > 100000) throw new Error('Invalid capture time or result count (maximum 100,000).');
  keys(value.job, jobKeys);
  if (!['search','browse','download'].includes(value.job.kind) || !['queued','running','auth_required','completed','partial','failed','cancelled'].includes(value.job.state) || typeof value.job.message !== 'string') throw new Error('Invalid collection status.');
  const seen = new Set();
  for (const item of value.items) {
    keys(item, itemKeys);
    if (typeof item.key !== 'string' || !item.key || item.key.length > 16384 || seen.has(item.key)) throw new Error('Invalid or duplicate item identity.');
    seen.add(item.key);
    if (typeof item.name !== 'string' || item.name.length > 4096 || typeof item.summary !== 'string' || item.summary.length > 65536 || typeof item.remote !== 'boolean' || !['file','folder','site','drive','item'].includes(item.kind)) throw new Error('Invalid result row.');
    if (item.size != null && (!Number.isFinite(item.size) || item.size < 0)) throw new Error('Invalid file size.');
    for (const key of ['web_url','modified']) if (item[key] != null && typeof item[key] !== 'string') throw new Error('Invalid result metadata.');
    reference(item.reference); if (item.parent != null) reference(item.parent);
    if (!object(item.properties)) throw new Error('Invalid captured properties.');
  }
  safeData(value);
  return value;
}

const icons = {
  search: ['M21 21l-4.5-4.5', 'M19 10.5a8.5 8.5 0 1 1-17 0 8.5 8.5 0 0 1 17 0'],
  folder: ['M3 7V5a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z','M3 8h18'],
  file: ['M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z','M14 2v6h6','M8 13h8M8 17h5'],
  download: ['M12 3v12m-5-5 5 5 5-5','M3 15v5a1 1 0 0 0 1 1h16a1 1 0 0 0 1-1v-5'],
  upload: ['M12 16V4m-5 5 5-5 5 5','M3 15v5a1 1 0 0 0 1 1h16a1 1 0 0 0 1-1v-5'],
  export: ['M14 3h7v7','M21 3 10 14','M10 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-5'],
  plug: ['m9 3-2 5m10-3-2 5','m5 7 12 5-2 5a5 5 0 0 1-9-4Z','m9 18-2 4'],
  globe: ['M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0','M2 12h20M12 2c5 5 5 15 0 20-5-5-5-15 0-20'],
  site: ['M3 21h18M5 21V7h14v14M9 7V3h6v4M9 11h1m4 0h1m-6 4h1m4 0h1M10 21v-3h4v3'],
  drive: ['M5 3h14l3 13v5H2v-5ZM2 16h20M6 19h.1M9 19h.1'],
  back: ['m12 5-7 7 7 7M5 12h15'],
  up: ['m5 9 7-6 7 6M12 3v17'],
  info: ['M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0','M12 11v6M12 7h.01'],
  layers: ['m12 2 10 5-10 5L2 7ZM2 12l10 5 10-5M2 17l10 5 10-5'],
  activity: ['M2 12h5l3-9 4 18 3-9h5'],
};
export function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  for (const [key, value] of Object.entries({viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '1.6', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': 'true'})) svg.setAttribute(key, value);
  for (const d of icons[name] || icons.file) { const path = document.createElementNS(svg.namespaceURI, 'path'); path.setAttribute('d', d); svg.append(path); }
  return svg;
}
