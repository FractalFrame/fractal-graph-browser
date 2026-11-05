import {api, bootstrap, saveJSON} from './api.js';
import {terminal, stateLabel, bytes, date, location, summaryText, filterResults, browseLocation, pageItems, validateImport, icon} from './results.js';

const $ = id => document.getElementById(id);
const state = {connections: [], connection: '', jobs: [], mode: 'search', collection: null, search: null, browse: null, history: [], page: 0, pageSize: 50, sort: null, direction: 1, selected: null, menuItem: null, propertiesItem: null};
for (const node of document.querySelectorAll('[data-icon]')) node.replaceChildren(icon(node.dataset.icon));
function el(tag, text, className) { const node = document.createElement(tag); if (text != null) node.textContent = text; if (className) node.className = className; return node; }
function button(text, action, className = '') { const node = el('button', text, className); node.type = 'button'; node.addEventListener('click', action); return node; }
function notice(message, error = false) { $('noticeText').textContent = message; $('notice').classList.toggle('error', error); $('notice').hidden = false; }
function fail(error) { notice(error.message || String(error), true); }
function connectionRequired() {
  if (!state.connection) { $('connectionPanel').open = true; $('accessToken').focus(); throw new Error('Set a connection first.'); }
  return state.connection;
}
function number(id, optional = false, multiplier = 1) {
  const input = $(id); if (!input.value.trim() && optional) return null;
  if (!input.checkValidity() || !Number.isFinite(Number(input.value)) || Number(input.value) <= 0) { input.reportValidity(); throw new Error(`Check ${input.closest('label').firstChild.textContent.trim()}.`); }
  return multiplier === 1 ? Number(input.value) : Math.floor(Number(input.value) * multiplier);
}
function limits() { return {max_results: number('maxResults', true), max_seconds: number('maxSeconds', true), request_rate: number('requestRate')}; }
function downloadOptions() { return {parallel: number('parallel'), bandwidth: number('bandwidth', true, 1048576), max_files: number('maxFiles', true), max_bytes: number('maxBytes', true, 1048576), limits: {...limits(), max_results: null}}; }
function mode(value) {
  state.mode = value;
  $('searchCard').hidden = value !== 'search'; $('browseCard').hidden = value !== 'browse';
  $('searchView').classList.toggle('active', value === 'search'); $('browseView').classList.toggle('active', value === 'browse');
  $('pageTitle').textContent = value === 'search' ? 'Search your workspace' : 'Browse your workspace';
}
function setCollection(collection) { state.collection = collection; state[state.mode] = collection; state.page = 0; state.selected = null; renderResults(); }
function connectionFields() {
  const current = state.connections.find(c => c.id === state.connection);
  $('connectionName').value = current?.label || '';
  $('userAgent').value = current?.user_agent || 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)';
  $('tenantId').value = current?.tenant_id || ''; $('tokenKind').value = current?.token_kind || 'delegated'; $('region').value = current?.region || ''; $('connectionRate').value = current?.request_rate || 4;
  $('accessToken').value = ''; $('accessToken').placeholder = current ? 'New token (blank to keep current)' : 'Paste a Graph bearer token';
  $('accessToken').required = !current;
  $('saveConnection').textContent = current ? 'Update connection' : 'Set connection'; $('clearConnection').disabled = !current;
}
function renderConnections(fill = false) {
  const selector = $('connectionSelect');
  const newOption = el('option', '+ New connection'); newOption.value = '';
  selector.replaceChildren(newOption, ...state.connections.map(connection => { const option = el('option', connection.label); option.value = connection.id; return option; })); selector.value = state.connection;
  const current = state.connections.find(c => c.id === state.connection);
  $('connectionLabel').textContent = current?.label || 'Not connected'; $('sidebarConnectionLabel').textContent = current?.label || 'Connect to Graph';
  $('connectionDot').classList.toggle('connected', !!current);
  if (fill) connectionFields();
}
$('connectionForm').addEventListener('submit', async event => {
  event.preventDefault(); $('saveConnection').disabled = true;
  try {
    const input = {label: $('connectionName').value.trim() || 'My workspace', user_agent: $('userAgent').value, tenant_id: $('tenantId').value.trim(), token_kind: $('tokenKind').value, region: $('region').value.trim(), request_rate: number('connectionRate')};
    if ($('accessToken').value.trim()) input.access_token = $('accessToken').value.trim();
    const connection = await api(state.connection ? `/api/connections/${state.connection}` : '/api/connections', input, state.connection ? 'PATCH' : 'POST');
    state.connection = connection.id; state.connections = await api('/api/connections'); renderConnections(true); $('connectionPanel').open = false;
    notice('Connection saved.'); await sync();
  } catch (error) { fail(error); } finally { $('accessToken').value = ''; $('saveConnection').disabled = false; }
});
$('connectionSelect').addEventListener('change', () => { state.connection = $('connectionSelect').value; renderConnections(true); renderJobs(); });
$('clearConnection').addEventListener('click', async () => {
  try { await api(`/api/connections/${state.connection}`, undefined, 'DELETE'); state.connections = await api('/api/connections'); state.connection = state.connections[0]?.id || ''; renderConnections(true); notice('Connection cleared.'); await sync(); } catch (error) { fail(error); }
});
for (const id of ['connectionToggle', 'connectionShortcut']) $(id).addEventListener('click', () => { $('connectionPanel').open = !$('connectionPanel').open; if ($('connectionPanel').open) $('connectionPanel').scrollIntoView({behavior: 'smooth', block: 'nearest'}); });
$('dismissNotice').addEventListener('click', () => { $('notice').hidden = true; });
function previewQuery() {
  const query = $('query').value.trim(), scope = $('searchScope').value.trim();
  $('effectiveQuery').textContent = query ? (scope.startsWith('https://') ? `(${query}) AND path:"${scope}"` : `${query}${scope ? ` · site scope ${scope} will be resolved` : ''}`) : 'Your query will appear here';
}
$('query').addEventListener('input', previewQuery); $('searchScope').addEventListener('input', previewQuery);
$('searchForm').addEventListener('submit', async event => {
  event.preventDefault(); $('runSearch').disabled = true;
  try {
    const scope = $('searchScope').value.trim();
    const job = await api('/api/searches', {connection_id: connectionRequired(), query: $('query').value.trim(), target: $('searchTarget').value, scope: scope ? (scope.startsWith('https://') ? {kind: 'site', site_url: scope} : {kind: 'site', site_id: scope}) : null, limits: limits(), page_size: 200});
    mode('search'); setCollection({id: job.id, info: job, items: [], title: 'Search results', crumbs: [], imported: false}); await sync();
  } catch (error) { fail(error); } finally { $('runSearch').disabled = false; }
});
async function navigate(reference, label = 'Location', reset = false, crumbs = null, options = {}) {
  try {
    const job = await api('/api/browse', {connection_id: options.connectionId || connectionRequired(), resource: reference, limits: limits()});
    const previous = state.collection;
    if (previous) state.history.push({mode: state.mode, collection: previous});
    if (state.history.length > 20) state.history.shift();
    const base = reset ? [] : crumbs || (state.mode === 'browse' ? previous?.crumbs || [] : previous ? [{label: 'Search results', snapshot: previous}] : []);
    mode('browse'); setCollection({id: job.id, info: job, items: [], title: label, crumbs: [...base, {label, reference}], imported: false, revealKey:options.revealKey}); await sync();
  } catch (error) { fail(error); }
}
$('browseKind').addEventListener('change', () => {
  const kind = $('browseKind').value;
  $('browseAddress').disabled = kind === 'me'; $('browseAddress').required = kind !== 'me';
  $('browseAddress').placeholder = ({me: 'No address needed', site: 'https://tenant.sharepoint.com/sites/Name or site ID', drive: 'Drive ID', user: 'User ID or principal name'})[kind]; $('browseItem').hidden = kind !== 'drive';
});
$('browseForm').addEventListener('submit', event => {
  event.preventDefault(); const kind = $('browseKind').value, address = $('browseAddress').value.trim();
  let reference = {kind};
  if (kind === 'site') reference[address.startsWith('https://') ? 'site_url' : 'site_id'] = address;
  if (kind === 'user') reference.user_id = address;
  if (kind === 'drive') { reference.drive_id = address; if ($('browseItem').value.trim()) { reference.kind = 'item'; reference.item_id = $('browseItem').value.trim(); } }
  navigate(reference, kind === 'me' ? 'My OneDrive' : address, true);
});
$('searchView').addEventListener('click', () => { mode('search'); state.collection = state.search; state.page = 0; renderResults(); });
$('browseView').addEventListener('click', () => { mode('browse'); state.collection = state.browse; state.page = 0; renderResults(); });
$('transfersView').addEventListener('click', () => $('jobsSection').scrollIntoView({behavior: 'smooth'}));
$('backButton').addEventListener('click', () => { const previous = state.history.pop(); if (previous) { mode(previous.mode); setCollection(previous.collection); } });
function parentReference(source) {
  const current = source?.info?.resource;
  if (!current) return null;
  if (current.parent) return current.parent;
  if (current.reference.site_id && current.kind === 'drive') return {kind: 'site', site_id: current.reference.site_id};
  return null;
}
let renderedRulesSource;
function renderFilterRules(force = false) {
  const source = state.collection;
  if (!force && renderedRulesSource === source) return;
  renderedRulesSource = source;
  if (source && !source.rules) source.rules = [{kind:'include', text:''}];
  const rules = source?.rules || [];
  const rows = rules.map((rule, index) => {
    const row = el('div', null, 'filter-rule'); row.dataset.ruleIndex = String(index);
    const kind = el('select'); kind.setAttribute('aria-label', `Rule ${index + 1} type`);
    for (const [value, label] of [['include','Include'],['exclude','Exclude']]) { const option = el('option', label); option.value = value; kind.append(option); }
    kind.value = rule.kind;
    kind.addEventListener('change', () => { rule.kind = kind.value; state.page = 0; source.revealKey = null; renderResults(); });
    const text = el('input'); text.type = 'search'; text.value = rule.text; text.placeholder = 'Keyword or phrase'; text.autocomplete = 'off'; text.setAttribute('aria-label', `Rule ${index + 1} text`);
    text.addEventListener('input', () => { rule.text = text.value; state.page = 0; source.revealKey = null; hideMenu(); renderResults(); });
    const count = el('span', '—', 'rule-count'); count.setAttribute('aria-label', `Rule ${index + 1} remaining results`);
    const actions = el('span', null, 'rule-order');
    for (const [symbol, delta] of [['↑',-1],['↓',1]]) {
      const move = button(symbol, () => { const next = index + delta; [rules[index], rules[next]] = [rules[next], rules[index]]; state.page = 0; source.revealKey = null; renderFilterRules(true); renderResults(); }, 'icon-button');
      move.disabled = index + delta < 0 || index + delta >= rules.length;
      move.setAttribute('aria-label', `Move rule ${index + 1} ${delta < 0 ? 'up' : 'down'}`); actions.append(move);
    }
    const remove = button('×', () => { rules.splice(index, 1); state.page = 0; source.revealKey = null; renderFilterRules(true); renderResults(); }, 'icon-button'); remove.setAttribute('aria-label', `Remove rule ${index + 1}`); actions.append(remove);
    row.append(el('span', String(index + 1), 'rule-index'), kind, text, count, actions);
    return row;
  });
  $('filterRules').replaceChildren(...rows);
  $('addIncludeRule').disabled = !source; $('addExcludeRule').disabled = !source; $('clearFilterRules').disabled = !rules.length;
}
function renderResults() {
  const source = state.collection, info = source?.info, collected = source?.items || [], size = state.pageSize;
  renderFilterRules();
  const filtered = filterResults(collected, source?.rules || []), items = filtered.items;
  const activeRules = filtered.steps.filter(step => step.active).length, filtering = activeRules > 0;
  $('filterRuleCount').textContent = String(activeRules);
  for (const [index, row] of [...$('filterRules').children].entries()) {
    const step = filtered.steps[index]; row.querySelector('.rule-count').textContent = step?.active ? `${step.before.toLocaleString()} → ${step.after.toLocaleString()}` : '—';
  }
  if (source?.revealKey) {
    const index = items.findIndex(item => item.key === source.revealKey);
    if (index >= 0) { state.selected = source.revealKey; state.page = Math.floor(index / size); source.revealKey = null; }
    else if (terminal(info.state)) source.revealKey = null;
  }
  const pageCount = Math.max(1, Math.ceil(items.length / size)); state.page = Math.min(state.page, pageCount - 1);
  $('collectionTitle').textContent = source?.title || 'Your results';
  $('resultCount').textContent = filtering ? `${items.length.toLocaleString()} / ${collected.length.toLocaleString()}` : collected.length.toLocaleString();
  $('resultCount').setAttribute('aria-label', filtering ? `${items.length} matching, ${collected.length} collected` : `${collected.length} collected`);
  $('collectionState').textContent = source?.imported ? 'Imported' : info ? stateLabel(info.state) : 'Ready'; $('collectionState').className = `state-badge ${source?.imported ? '' : info?.state || ''}`;
  $('exportButton').disabled = !source;
  $('cancelSearch').hidden = !source?.id || terminal(info?.state); $('backButton').disabled = !state.history.length;
  $('collectionMessage').textContent = source ? source.imported ? `Imported · ${new Date(source.capturedAt * 1000).toLocaleString()} · ${stateLabel(info.state)}` : `${info.message}${info.reported_total != null && info.reported_total !== info.collected ? ` · ${info.reported_total.toLocaleString()} reported matches` : ''}` : '';
  const crumbs = source?.crumbs || []; $('breadcrumbs').hidden = !crumbs.length; $('breadcrumbs').replaceChildren();
  crumbs.forEach((crumb, index) => { if (index) $('breadcrumbs').append(el('span', '/')); const node = button(crumb.label, () => { if (crumb.snapshot) { mode('search'); setCollection(crumb.snapshot); } else navigate(crumb.reference, crumb.label, false, crumbs.slice(0, index)); }); node.disabled = index === crumbs.length - 1; $('breadcrumbs').append(node); });
  const focused = document.activeElement?.closest('[data-key]')?.dataset.key;
  const rows = [];
  if (state.mode === 'browse' && source) {
    const parent = parentReference(source); const row = el('tr', null, 'parent-row'); row.tabIndex = parent ? 0 : -1; row.setAttribute('aria-disabled', String(!parent));
    const cell = el('td'); cell.colSpan = 4; const name = el('span', null, 'item-name'), mark = el('span', null, 'file-icon');
    mark.append(icon('up')); name.append(mark, el('span', 'Parent directory')); cell.append(name); row.append(cell);
    if (parent) { row.addEventListener('click', () => navigate(parent, 'Parent directory', true)); row.addEventListener('keydown', event => { if (event.key === 'Enter') navigate(parent, 'Parent directory', true); }); }
    else { row.title = 'This is the top of the current location'; row.style.opacity = '.45'; }
    rows.push(row);
  }
  for (const item of pageItems(items, state.page, size, state.sort, state.direction)) {
    const row = el('tr'); row.tabIndex = 0; row.dataset.key = item.key; row.classList.toggle('selected', item.key === state.selected);
    const nameCell = el('td'), name = el('span', null, 'item-name'), mark = el('span', null, `file-icon ${item.kind}`);
    mark.append(icon(['folder','site','drive'].includes(item.kind) ? item.kind : 'file'));
    const copy = el('span', null, 'item-copy'); copy.append(el('span', item.name, 'item-title'));
    const context = summaryText(item.summary);
    if (context) { const snippet = el('span', context, 'item-summary'); snippet.title = context; copy.append(snippet); }
    name.append(mark, copy);
    nameCell.append(name); nameCell.title = item.name;
    const place = el('td', location(item)); place.title = item.web_url || place.textContent;
    row.append(nameCell, place, el('td', date(item.modified)), el('td', ['folder','site','drive'].includes(item.kind) ? '—' : bytes(item.size)));
    row.addEventListener('click', event => activate(item, event));
    row.addEventListener('contextmenu', event => { event.preventDefault(); showMenu(item, event.clientX, event.clientY); });
    row.addEventListener('keydown', event => {
      if (event.key === 'Enter') { event.preventDefault(); activate(item, event); }
      else if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) { event.preventDefault(); const box = row.getBoundingClientRect(); showMenu(item, box.left + 40, box.top + 20, true); }
      else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { event.preventDefault(); (event.key === 'ArrowDown' ? row.nextElementSibling : row.previousElementSibling)?.focus(); }
    }); rows.push(row);
  }
  $('resultRows').replaceChildren(...rows);
  if (focused) [...$('resultRows').children].find(row => row.dataset.key === focused)?.focus({preventScroll: true});
  $('emptyState').hidden = items.length > 0;
  $('emptyTitle').textContent = !source ? 'No results yet' : filtering && collected.length ? 'No matches' : !terminal(info.state) && !source.imported ? 'Collecting…' : info.state === 'failed' ? 'Collection failed' : 'No items';
  $('emptyText').textContent = !source ? 'Search or import a collection.' : filtering && collected.length ? '' : source.imported ? '' : info.message;
  const summary = items.length ? `${(state.page * size + 1).toLocaleString()}–${Math.min((state.page + 1) * size, items.length).toLocaleString()} of ${items.length.toLocaleString()}${filtering ? ` matching · ${collected.length.toLocaleString()} collected` : ' collected'}` : filtering ? `0 matching · ${collected.length.toLocaleString()} collected` : 'No items to display';
  for (const suffix of ['', 'Top']) {
    $(`pageSummary${suffix}`).textContent = summary;
    $(`pageNumber${suffix}`).textContent = `${state.page + 1} / ${pageCount}`;
    $(`previousPage${suffix}`).disabled = !state.page; $(`nextPage${suffix}`).disabled = state.page + 1 >= pageCount;
    $(`pageSize${suffix}`).value = String(size);
  }
}
let locationRequest = 0;
async function openResultLocation(item) {
  const request = ++locationRequest;
  try {
    const connectionId = connectionRequired();
    let target = browseLocation(item);
    if (!target) target = browseLocation(await api('/api/items/properties', {connection_id:connectionId, resource:item.reference}));
    if (request !== locationRequest) return;
    if (!target) throw new Error('The parent folder could not be resolved.');
    hideMenu(); await navigate(target.resource, target.label, false, null, {connectionId, revealKey:target.revealKey});
  } catch (error) { fail(error); }
}
async function activate(item, event) {
  if (['folder','site','drive'].includes(item.kind)) return navigate(item.reference, item.name);
  if (item.kind === 'item' && state.connection) {
    try { const resolved = await api('/api/items/properties', {connection_id: state.connection, resource: item.reference}); if (['folder','site','drive'].includes(resolved.kind)) return navigate(resolved.reference, resolved.name); item = resolved; } catch (error) { fail(error); }
  }
  const box = event.currentTarget?.getBoundingClientRect?.();
  showMenu(item, event.clientX || (box?.left || 300) + 40, event.clientY || (box?.top || 250) + 20, event.type === 'keydown');
}
function showMenu(item, x, y, focus = false) {
  state.menuItem = item; state.selected = item.key;
  for (const row of $('resultRows').children) row.classList.toggle('selected', row.dataset.key === item.key);
  $('menuDownload').disabled = item.kind === 'site'; $('menuDownload').title = item.kind === 'site' ? 'Open the site and choose a document library or folder' : '';
  const menu = $('itemMenu'); menu.hidden = false;
  menu.style.left = `${Math.max(8, Math.min(x, innerWidth - menu.offsetWidth - 10))}px`; menu.style.top = `${Math.max(8, Math.min(y, innerHeight - menu.offsetHeight - 10))}px`;
  if (focus) [...menu.querySelectorAll('button')].find(button => !button.disabled)?.focus();
}
function hideMenu() { $('itemMenu').hidden = true; }
document.addEventListener('pointerdown', event => { if (!$('itemMenu').contains(event.target)) hideMenu(); });
document.addEventListener('keydown', event => {
  if (event.key === 'Escape') { hideMenu(); [...$('resultRows').children].find(row => row.dataset.key === state.selected)?.focus({preventScroll: true}); }
  if (event.key === '/' && !['INPUT','TEXTAREA','SELECT'].includes(document.activeElement.tagName) && !$('propertiesDialog').open) { event.preventDefault(); mode('search'); $('query').focus(); }
});
$('itemMenu').addEventListener('keydown', event => { if (['ArrowDown','ArrowUp'].includes(event.key)) { event.preventDefault(); const buttons = [...$('itemMenu').querySelectorAll('button:not(:disabled)')]; buttons[(buttons.indexOf(document.activeElement) + 1) % buttons.length]?.focus(); } });
$('menuOpenDirectory').addEventListener('click', () => { hideMenu(); openResultLocation(state.menuItem); });
$('menuDownload').addEventListener('click', async () => {
  hideMenu(); const item = state.menuItem;
  try { await api('/api/downloads', {connection_id: connectionRequired(), resource: item.reference, options: downloadOptions()}); notice(`Download queued: ${item.name}`); await sync(); } catch (error) { fail(error); }
});
function properties(item, live = false) {
  state.propertiesItem = item; $('propertiesTitle').textContent = item.name; $('propertiesSource').textContent = live ? 'Live metadata' : 'Captured metadata'; $('propertiesContent').textContent = JSON.stringify({...item.properties, ...(item.summary ? {search_summary: summaryText(item.summary)} : {}), resource_reference: item.reference}, null, 2); $('propertiesStatus').textContent = '';
  if (!$('propertiesDialog').open) $('propertiesDialog').showModal();
}
$('menuProperties').addEventListener('click', () => { hideMenu(); properties(state.menuItem); });
$('closeProperties').addEventListener('click', () => $('propertiesDialog').close());
$('refreshProperties').addEventListener('click', async () => {
  $('refreshProperties').disabled = true;
  try { const item = await api('/api/items/properties', {connection_id: connectionRequired(), resource: state.propertiesItem.reference}); properties(item, true); }
  catch (error) { $('propertiesStatus').textContent = error.message; }
  finally { $('refreshProperties').disabled = false; }
});
for (const suffix of ['', 'Top']) {
  $(`previousPage${suffix}`).addEventListener('click', () => { state.page--; renderResults(); });
  $(`nextPage${suffix}`).addEventListener('click', () => { state.page++; renderResults(); });
  $(`pageSize${suffix}`).addEventListener('change', event => { state.pageSize = Number(event.target.value); state.page = 0; renderResults(); });
}
for (const kind of ['include', 'exclude']) $(`add${kind === 'include' ? 'Include' : 'Exclude'}Rule`).addEventListener('click', () => {
  const source = state.collection; if (!source) return;
  source.rules.push({kind, text:''}); state.page = 0; source.revealKey = null; renderFilterRules(true); renderResults(); $('filterRules').lastElementChild.querySelector('input').focus();
});
$('clearFilterRules').addEventListener('click', () => { if (!state.collection) return; state.collection.rules = []; state.page = 0; renderFilterRules(true); renderResults(); });
for (const header of document.querySelectorAll('[data-sort]')) header.addEventListener('click', () => { state.direction = state.sort === header.dataset.sort ? -state.direction : 1; state.sort = header.dataset.sort; renderResults(); });
$('cancelSearch').addEventListener('click', async () => { try { await api(`/api/jobs/${state.collection.id}/cancel`, {}); await sync(); } catch (error) { fail(error); } });
async function exportJob(id) { const value = await api(`/api/jobs/${id}/export`); saveJSON(value, `graph-results-${id.slice(0, 8)}.json`); }
$('exportButton').addEventListener('click', async () => { try { const source = state.collection; if (source.id) await exportJob(source.id); else saveJSON({format: 'fractal-graph-browser-results', schema_version: 1, captured_at: source.capturedAt, job: source.info, items: source.items}); } catch (error) { fail(error); } });
$('importButton').addEventListener('click', () => $('importFile').click());
$('importFile').addEventListener('change', async () => {
  const file = $('importFile').files[0]; if (!file) return;
  try {
    if (file.size > 64 * 1024 * 1024) throw new Error('The import exceeds the 64 MiB limit.');
    const snapshot = validateImport(JSON.parse(await file.text()));
    mode('search'); setCollection({id: null, title: file.name, imported: true, capturedAt: snapshot.captured_at, info: snapshot.job, items: snapshot.items, crumbs: []});
    notice(`Imported ${snapshot.items.length.toLocaleString()} items.`);
  } catch (error) { fail(error); } finally { $('importFile').value = ''; }
});
function renderJobs() {
  const jobs = state.jobs.filter(job => !state.connection || job.connection_id === state.connection);
  $('jobCount').textContent = `${jobs.length} ${jobs.length === 1 ? 'job' : 'jobs'}`;
  $('transferCount').textContent = jobs.filter(job => job.kind === 'download' && !terminal(job.state)).length;
  const expanded = new Set([...$('jobsList').querySelectorAll('details[open]')].map(node => node.dataset.id));
  const focusedAction = document.activeElement?.dataset.action, focusedJob = document.activeElement?.closest('[data-job]')?.dataset.job;
  const cards = jobs.map(job => {
    const card = el('div', null, 'job-card'); card.dataset.job = job.id;
    const top = el('div', null, 'job-top'), mark = el('span'); mark.append(icon(job.kind === 'download' ? 'download' : job.kind === 'browse' ? 'folder' : 'search'));
    const title = job.resource?.name || job.metadata?.query || (job.kind === 'download' ? 'Download' : 'Opening location');
    const titleButton = button(title, async () => {
      if (job.kind === 'download') { card.querySelector('details').open = true; return; }
      mode(job.kind === 'browse' ? 'browse' : 'search'); setCollection({id: job.id, title: job.resource?.name || 'Search results', info: job, items: [], crumbs: [], imported: false}); await sync();
    }, 'job-title'); titleButton.title = title;
    top.append(mark, titleButton, el('span', job.kind === 'download' && job.state === 'running' ? 'Downloading' : stateLabel(job.state), `state-badge ${job.state}`));
    const actions = el('div', null, 'job-actions');
    function action(text, route, method = 'POST') { const node = button(text, async () => {
      try {
        if (route === 'export') { await exportJob(job.id); return; }
        await api(`/api/jobs/${job.id}${route ? `/${route}` : ''}`, method === 'DELETE' ? undefined : {}, method);
        if (method === 'DELETE' && state.collection?.id === job.id) { state.collection.id = null; state.collection.imported = true; state.collection.capturedAt = Math.floor(Date.now() / 1000); renderResults(); }
        await sync();
      } catch (error) { fail(error); }
    }); node.dataset.action = text; actions.append(node); }
    if (job.state === 'auth_required') action('Resume', 'resume');
    if (!terminal(job.state)) action('Cancel', 'cancel');
    else { if (job.kind !== 'download') action('Export', 'export'); action('Release', '', 'DELETE'); }
    top.append(actions); card.append(top);
    const meta = el('div', null, 'job-bottom');
    meta.append(el('span', job.kind === 'download' ? `${job.files_done} / ${job.files_discovered} files · ${bytes(job.bytes)}` : `${job.collected.toLocaleString()} items`), el('span', job.message)); card.append(meta);
    const details = el('details'); details.dataset.id = job.id; details.open = expanded.has(job.id); details.append(el('summary', 'Details'));
    details.append(el('pre', [job.output_path ? job.output_path : '', ...job.errors.map(error => `${error.name}: ${error.message}`)].filter(Boolean).join('\n') || '—'));
    card.append(details); return card;
  });
  $('jobsList').replaceChildren(...(cards.length ? cards : [el('div', 'No background activity', 'jobs-empty')]));
  if (focusedJob && focusedAction) [...$('jobsList').querySelectorAll('[data-job]')].find(node => node.dataset.job === focusedJob)?.querySelectorAll('button').forEach(button => { if (button.dataset.action === focusedAction) button.focus({preventScroll: true}); });
}
$('clearFinished').addEventListener('click', async () => {
  try {
    for (const job of state.jobs.filter(job => terminal(job.state) && (!state.connection || job.connection_id === state.connection))) {
      if (state.collection?.id === job.id) { state.collection.id = null; state.collection.imported = true; state.collection.capturedAt = Math.floor(Date.now() / 1000); }
      await api(`/api/jobs/${job.id}`, undefined, 'DELETE');
    }
    await sync(); renderResults();
  } catch (error) { fail(error); }
});
let syncing = false, again = false;
async function sync() {
  if (syncing) { again = true; return; }
  syncing = true;
  try {
    do {
      again = false;
      const [jobs, connections] = await Promise.all([api('/api/jobs'), api('/api/connections')]);
      state.jobs = jobs; state.connections = connections;
      if (state.connection && !connections.some(connection => connection.id === state.connection)) state.connection = connections[0]?.id || '';
      renderConnections(); renderJobs();
      const source = state.collection;
      if (source?.id) {
        const info = jobs.find(job => job.id === source.id);
        if (info && (info.revision !== source.renderedRevision || source.items.length < info.collected)) {
          source.info = info;
          while (source.items.length < info.collected) {
            const batch = await api(`/api/jobs/${source.id}/results?offset=${source.items.length}&limit=1000`);
            if (!batch.items.length) break;
            source.items.push(...batch.items);
          }
          source.renderedRevision = info.revision;
          if (info.resource) { source.title = info.resource.name; if (source.crumbs.length) source.crumbs.at(-1).label = info.resource.name; }
          if (state.collection === source) renderResults();
        }
      }
    } while (again);
  } catch (error) { $('streamStatus').textContent = 'Reconnecting…'; }
  finally { syncing = false; }
}
function startEvents() {
  if ('SharedWorker' in window) {
    try {
      const worker = new SharedWorker('/events-worker.js', {name: 'fractal-graph-events'}); worker.port.start();
      worker.port.onmessage = event => {
        if (event.data.type === 'online') $('streamStatus').textContent = 'Live updates';
        else if (event.data.type === 'offline') $('streamStatus').textContent = 'Reconnecting…';
        else scheduleSync();
      };
      worker.onerror = () => { $('streamStatus').textContent = 'Polling updates'; };
      window.addEventListener('pagehide', () => worker.port.postMessage('close'), {once: true});
    } catch { $('streamStatus').textContent = 'Polling updates'; }
  } else $('streamStatus').textContent = 'Polling updates';
  setInterval(sync, 3000);
}
let scheduled;
function scheduleSync() { if (!scheduled) scheduled = setTimeout(() => { scheduled = null; sync(); }, 120); }
try {
  const initial = await bootstrap(); state.connections = initial.connections; state.connection = initial.connections[0]?.id || ''; $('downloadRoot').textContent = initial.download_root; renderConnections(true); renderResults(); await sync(); startEvents();
} catch (error) { fail(error); $('streamStatus').textContent = 'Server unavailable'; }
