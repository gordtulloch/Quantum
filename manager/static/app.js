'use strict';
const key = document.querySelector('meta[name=quantum-key]').content;
const $ = id => document.getElementById(id);
let state = null, after = 0, pid = null, busy = false, polling = false;

async function api(path, body) {
  const response = await fetch('/api/' + path, {
    method: body === undefined ? 'GET' : 'POST',
    headers: {'X-Quantum-Manager': key, 'Content-Type': 'application/json'},
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const reply = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(reply.error || `The manager answered ${response.status}. Reload the page.`);
  return reply;
}

function showError(message) {
  $('error').textContent = message || '';
  $('error').hidden = !message;
}

// Run an action, showing why it failed.
async function act(path, body = {}) {
  if (busy) return;
  busy = true;
  showError('');
  render();
  try { await api(path, body); }
  catch (e) { showError(e.message); }
  busy = false;
  await poll();
}

function fill(select, items, grouped) {
  const chosen = new Set([...select.selectedOptions].map(o => o.value));
  const signature = JSON.stringify(items);
  if (select.dataset.signature === signature) return;
  select.dataset.signature = signature;
  select.replaceChildren();
  const groups = {};
  for (const d of items) {
    const option = new Option(d.label, d.name, false, chosen.has(d.name));
    if (!grouped) { select.add(option); continue; }
    if (!groups[d.group]) {
      groups[d.group] = document.createElement('optgroup');
      groups[d.group].label = d.group;
      select.append(groups[d.group]);
    }
    groups[d.group].append(option);
  }
}

function cell(text, className) {
  const td = document.createElement('td');
  td.textContent = text;
  if (className) td.className = className;
  return td;
}

function render() {
  if (!state) return;
  const {status, settings, available, running} = state;
  $('state').textContent = busy ? 'Working…' : status ? 'Running' : 'Stopped';
  $('state').className = 'badge ' + (status ? 'on' : 'off');
  $('detail').textContent = status
    ? `INDI on port ${status.indi_port}, process ${status.pid}, up ${status.uptime_s} s, version ${status.version}`
    : (state.problem || '');
  $('start').disabled = busy || !!status || !!state.problem;
  $('stop').disabled = busy || !status;

  if (document.activeElement !== $('port')) $('port').value = settings.port;
  $('port').disabled = !!status;
  $('stop_with_page').checked = settings.stop_with_page;
  $('auto_start').checked = settings.auto_start;

  const wanted = new Set(settings.drivers);
  const search = $('search').value.trim().toLowerCase();
  fill($('available'), available.filter(d => !wanted.has(d.name) &&
    `${d.label} ${d.name} ${d.group}`.toLowerCase().includes(search)), true);
  fill($('selected'), available.filter(d => wanted.has(d.name)), false);
  $('add').disabled = $('remove').disabled = busy;

  $('running').replaceChildren(...running.map(d => {
    const tr = document.createElement('tr');
    const button = document.createElement('button');
    button.textContent = 'Restart';
    button.disabled = busy;
    button.onclick = () => act(`drivers/${encodeURIComponent(d.name)}/restart`);
    const last = document.createElement('td');
    last.append(button);
    tr.append(cell(d.label), cell(d.state, 'state-' + d.state), cell(d.devices.join(', ')), cell(d.restarts), last);
    return tr;
  }));
}

async function poll() {
  if (polling) return;
  polling = true;
  try {
    const next = await api(`state?after=${after}&pid=${pid ?? 0}`);
    const now = next.status ? next.status.pid : null;
    const log = $('log');
    if (now !== null && now !== pid) { log.textContent = ''; pid = now; }
    if (now !== null) after = next.next;
    if (next.log.length) {
      const atEnd = log.scrollTop + log.clientHeight >= log.scrollHeight - 4;
      const lines = (log.textContent + next.log.map(l => l.text + '\n').join('')).split('\n');
      log.textContent = lines.slice(-1001).join('\n');
      if (atEnd) log.scrollTop = log.scrollHeight;
    }
    state = next;
    render();
  } catch (e) {
    $('state').textContent = 'Manager not answering';
    $('state').className = 'badge off';
  } finally {
    polling = false;
  }
}

function choose(from, add) {
  const names = [...$(from).selectedOptions].map(o => o.value);
  if (!names.length || !state) return;
  const current = state.settings.drivers;
  act('drivers', {drivers: add ? [...current, ...names] : current.filter(n => !names.includes(n))});
}

$('start').onclick = () => act('server/start');
$('stop').onclick = () => act('server/stop');
$('add').onclick = () => choose('available', true);
$('remove').onclick = () => choose('selected', false);
$('available').ondblclick = () => choose('available', true);
$('selected').ondblclick = () => choose('selected', false);
$('search').oninput = render;
$('port').onchange = () => act('settings', {port: Number($('port').value)});
for (const id of ['stop_with_page', 'auto_start'])
  $(id).onchange = () => act('settings', {[id]: $(id).checked});

poll();
setInterval(poll, 1500);
