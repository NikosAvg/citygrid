'use strict';
// Night shading, sea and air, spots, watched places, views, summary and tour.
// Shares the globals of the main page.

const style = document.createElement('style');
style.textContent = `
  #panel { left:396px; top:104px; width:300px; max-height:calc(100vh - 212px); overflow-y:auto; z-index:2; white-space:pre-line }
  #panel[hidden] { display:none }
  #panel .line { display:flex; gap:6px; align-items:center; white-space:normal; margin:4px 0 }
  #panel .line span { flex:1; cursor:pointer }
  #panel input[type=text] { width:150px }
  #info button { margin-top:6px }
  body.tour .box:not(#head):not(#ticker):not(#alarm), body.tour #layers, body.tour #tools, body.tour #find, body.tour #found, body.tour #keyform { display:none }
  body.tour { cursor:none }`;
document.head.append(style);
document.body.insertAdjacentHTML('beforeend', '<div id="panel" class="box" hidden></div>');

let settings = { places:[], views:[], level:4, notify:false }, spot = null, open = null;

const unproject = (x, y) => {
  const s = scale(), cx = innerWidth/2 - 100, cy = innerHeight/2 + 8;
  return [view.lat - (y - cy)/(s*view.tilt*1.28), view.lon + (x - cx)/(s*.78)];
};
// Nothing is saved before the stored settings have been read.
const save = () => first || fetch('api/settings', { method:'POST', headers:{'X-CityGrid':'1'}, body: JSON.stringify(settings) });
const button = (label, run) => { const b = el('button', label); b.type = 'button'; b.onclick = run; return b; };

// The night side, from the sun's position at the moment shown.
function night() {
  const t = new Date(clockNow()*1000);
  const day = (t - Date.UTC(t.getUTCFullYear(), 0, 1))/864e5 + 1;
  const tilt = -23.44 * Math.cos(2*Math.PI*(day + 10)/365) * Math.PI/180;
  const b = 2*Math.PI*(day - 81)/364, drift = 9.87*Math.sin(2*b) - 7.53*Math.cos(b) - 1.5*Math.sin(b);
  const sun = (12 - (t.getUTCHours() + t.getUTCMinutes()/60 + drift/60)) * 15;
  const [s, w, n, e] = seen(), dark = tilt > 0 ? s : n, edge = [];
  for (let i = 0; i <= 90; i++) {
    const lon = w + (e - w)*i/90;
    const lat = Math.atan(-Math.cos((lon - sun)*Math.PI/180)/Math.tan(tilt || 1e-6))*180/Math.PI;
    edge.push(project(lon, Math.min(n, Math.max(s, lat))));
  }
  g.beginPath(); edge.forEach(([x, y], i) => i ? g.lineTo(x, y) : g.moveTo(x, y));
  g.lineTo(...project(e, dark)); g.lineTo(...project(w, dark)); g.closePath();
  g.fillStyle = 'rgba(0,0,12,.45)'; g.fill();
  g.beginPath(); edge.forEach(([x, y], i) => i ? g.lineTo(x, y) : g.moveTo(x, y));
  g.strokeStyle = 'rgba(255,193,77,.25)'; g.lineWidth = 1; g.stroke();
}

window.under = () => {
  if (show.night) night();
  // Watched places and the radius their quake alerts cover.
  g.font = '11px ui-monospace,Menlo,monospace'; g.textAlign = 'center';
  for (const p of settings.places) {
    const [x, y] = project(p.lon, p.lat), ry = (100/111)*scale()*view.tilt*1.28;
    const rx = (100/(111*Math.cos(p.lat*Math.PI/180)))*scale()*.78;
    g.setLineDash([3, 5]); g.strokeStyle = 'rgba(255,255,255,.35)'; g.beginPath(); g.ellipse(x, y, rx, ry, 0, 0, 7); g.stroke(); g.setLineDash([]);
    g.fillStyle = '#fff'; g.fillText('◆ ' + p.name, x, y - 8);
  }
};

const airColor = a => a <= 20 ? '#4dffb0' : a <= 40 ? '#b6f04d' : a <= 60 ? '#ffc14d' : a <= 80 ? '#ff7a1a' : '#ff3b5c';
window.over = live => {
  if (!live) return;
  if (show.sea) for (const w of state.sea.data || []) {
    const [x, y] = project(w.lon, w.lat), to = ((w.wave_direction ?? 0) + 180)*Math.PI/180;
    const h = w.wave_height, len = 6 + Math.min(h, 6)*3;
    g.strokeStyle = h < 1 ? '#3d8bff' : h < 2.5 ? '#6ee7f5' : '#ffc14d'; g.lineWidth = 2;
    g.save(); g.translate(x, y); g.scale(1, view.tilt); g.rotate(to);
    g.beginPath(); g.moveTo(-len/2, len/4); g.lineTo(0, -len/2); g.lineTo(len/2, len/4); g.stroke(); g.restore();
    hits.push({x, y, kind:'m', id:w.lat + ',' + w.lon, head:'SEA', text:`waves ${h.toFixed(1)} m${w.wave_period ? ' every ' + Math.round(w.wave_period) + ' s' : ''}${w.sea_surface_temperature == null ? '' : '\nwater ' + w.sea_surface_temperature + ' °C'}`});
  }
  if (show.air) for (const a of state.air.data || []) {
    const [x, y] = project(a.lon, a.lat);
    g.globalAlpha = .28; g.fillStyle = airColor(a.european_aqi); g.beginPath(); g.ellipse(x, y, 22, 22*view.tilt, 0, 0, 7); g.fill(); g.globalAlpha = 1;
    g.beginPath(); g.arc(x, y - 1, 3, 0, 7); g.fill();
    hits.push({x, y, kind:'a', id:a.lat + ',' + a.lon, head:'AIR', text:`${a.name ? a.name + '\n' : ''}European air quality index ${a.european_aqi}\nPM2.5 ${a.pm2_5} · PM10 ${a.pm10} µg/m³`});
  }
};

// Click on empty map: what it is like there.
const basePick = pick;
pick = async function (hit, at) {
  if (hit || !at) { spot = null; return basePick(hit); }
  const [lat, lon] = unproject(at.clientX, at.clientY);
  if (Math.abs(lat) > 85 || Math.abs(lon) > 180) return;
  const mine = spot = { lat, lon };
  picked = { kind:'spot', id:'spot', head:'THIS SPOT', text:`${lat.toFixed(2)}, ${lon.toFixed(2)}\nlooking…` };
  for (let i = 0; i < 40 && spot === mine; i++) {
    const found = await (await fetch(`api/spot?lat=${lat.toFixed(4)}&lon=${lon.toFixed(4)}`)).json();
    if (spot !== mine || picked?.kind !== 'spot') return;
    if (!found.pending) {
      const w = found.weather, a = found.air, s = found.sea;
      picked.text = [`${lat.toFixed(2)}, ${lon.toFixed(2)}`,
        w ? `${w.temperature_2m} °C · ${sky(w.weather_code)}\nwind ${w.wind_speed_10m} km/h from ${compass(w.wind_direction_10m)}` : 'weather unavailable',
        a ? `air quality index ${a.european_aqi}` : 'air quality unavailable',
        s ? `waves ${s.wave_height} m${s.sea_surface_temperature == null ? '' : ' · water ' + s.sea_surface_temperature + ' °C'}` : ''].filter(Boolean).join('\n');
      return;
    }
    await new Promise(r => setTimeout(r, 500));
  }
  if (spot === mine && picked?.kind === 'spot') picked.text += '\nno answer';
};
const watch = button('WATCH THIS SPOT', () => {
  if (!spot || settings.places.length >= 5) return;
  settings.places.push({ name: `Place ${settings.places.length + 1}`, lat: spot.lat, lon: spot.lon });
  save(); watch.textContent = 'WATCHING — rename it in PLACES';
});
$('info').append(watch);
const baseInfo = info;
info = function () {
  const isSpot = picked?.kind === 'spot';
  if (!isSpot) spot = null;
  if (watch.hidden !== !isSpot) { watch.hidden = !isSpot; watch.textContent = 'WATCH THIS SPOT'; }
  $('info').style.top = $('head').offsetHeight + 24 + 'px';
  if (!isSpot) return baseInfo();
  $('info').hidden = false;
  const [x, y] = project(spot.lon, spot.lat);
  g.strokeStyle = '#fff'; g.lineWidth = 1; g.beginPath(); g.arc(x, y, 6, 0, 7); g.stroke();
  $('infohead').textContent = picked.head;
  if ($('infotext').textContent !== picked.text) $('infotext').textContent = picked.text;
};

// Watched places, saved views and notifications.
function placesPanel() {
  const p = $('panel'); p.replaceChildren(el('h2', 'WATCHED PLACES'));
  const rows = (list, label) => list.forEach((item, i) => {
    const row = el('div', '', 'line');
    const name = el('input', ''); name.type = 'text'; name.value = item.name; name.maxLength = 40;
    name.onchange = () => { item.name = name.value.trim() || item.name; save(); };
    row.append(name, button('GO', () => go([item.name, item.lat, item.lon, label === 'view' ? item.zoom : 3])), button('×', () => { list.splice(i, 1); save(); placesPanel(); }));
    p.append(row);
  });
  rows(settings.places, 'place');
  p.append(el('div', settings.places.length ? '' : 'Click an empty spot on the map to watch it.', 'dim'));
  p.append(el('h2', 'SAVED VIEWS'));
  rows(settings.views, 'view');
  p.append(button('SAVE THIS VIEW', () => {
    if (settings.views.length >= 8) return;
    settings.views.push({ name:`View ${settings.views.length + 1}`, lat:view.lat, lon:view.lon, zoom:view.zoom }); save(); placesPanel();
  }));
  const label = el('label', '', 'line'), box = el('input', '');
  box.type = 'checkbox'; box.checked = settings.notify;
  box.onchange = async () => {
    settings.notify = box.checked; save();
    if (box.checked && !state?.native && window.Notification) await Notification.requestPermission();
  };
  label.append(box, el('span', 'notify me of alerts'));
  p.append(label);
}

function summaryPanel() {
  const p = $('panel'), t = nowS();
  const day = (state?.quakes.data || []).filter(q => t - Date.parse(q.time)/1000 < 86400 && within(GREECE, q));
  const top = (list, key) => list.length ? list.reduce((a, b) => b[key] > a[key] ? b : a) : null;
  const quake = top(day, 'mag'), wx = (state?.weather.data || []).filter(w => within(seen(), w));
  const wind = top(wx, 'wind'), warm = top(wx, 'temp'), power = state?.power.data;
  const lines = [
    `Earthquakes in Greece, 24h: ${day.length}`,
    quake && `Strongest: M${quake.mag.toFixed(1)} ${quake.place}`,
    wind && `Windiest in view now: ${wind.name || wind.lat + ', ' + wind.lon} ${Math.round(wind.wind)} km/h`,
    warm && `Warmest in view now: ${warm.name || warm.lat + ', ' + warm.lon} ${Math.round(warm.temp)}°`,
    power && `Grid load peak (${power.day}): ${(Math.max(...power.hours)/1000).toFixed(1)} GW`,
    state?.has_firms_key || state?.demo ? `Heat spots in view, 48h: ${(state.fires.data || []).filter(f => within(seen(), f)).length}` : 'Heat spots: no NASA key',
    `Aircraft in view: ${(state?.flights.data || []).filter(f => within(seen(), f)).length}`,
    `Ships in view: ${(state?.ships.data || []).filter(f => within(seen(), f)).length}`,
  ].filter(Boolean);
  p.replaceChildren(el('h2', 'SUMMARY'), el('div', lines.join('\n\n')));
}

function panel(which) {
  open = open === which ? null : which;
  $('panel').hidden = !open;
  if (open === 'places') placesPanel();
  if (open === 'summary') summaryPanel();
}
$('mine').onclick = () => panel('places');
$('summary').onclick = () => panel('summary');

// Layer choices and the alert level are remembered.
window.layers = () => { try { localStorage.setItem('layers', JSON.stringify(show)); } catch (e) {} };
try {
  Object.assign(show, JSON.parse(localStorage.getItem('layers')) || {});
  for (const b of document.querySelectorAll('[data-l]')) b.classList.toggle('on', show[b.dataset.l]);
} catch (e) {}
$('level').onchange = () => { settings.level = Number($('level').value); save(); };

// Alerts come from the engine; each is shown once.
let shown = [];
try { shown = JSON.parse(localStorage.getItem('shown')) || []; } catch (e) {}
let first = true;
window.after = () => {
  // Only this page changes settings, so they are read once.
  if (first) {
    first = false;
    settings = state.settings;
    if (open === 'places') placesPanel();
    const level = [...$('level').options].find(o => Number(o.value) === settings.level);
    if (level) $('level').value = level.value;
  }
  if (open === 'summary') summaryPanel();
  if (past !== null) return;
  const next = [...state.alerts].reverse().find(a => !shown.includes(a.key + a.at) && state.now - a.at < 1800);
  if (!next) return;
  shown = [...shown, next.key + next.at].slice(-100);
  try { localStorage.setItem('shown', JSON.stringify(shown)); } catch (e) {}
  const box = $('alarm');
  box.textContent = `${state.demo ? 'DEMO · ' : ''}${next.title.toUpperCase()}\n${next.body}\nclick to view`;
  box.hidden = false;
  box.onclick = () => { box.hidden = true; Object.assign(view, { lat:next.lat, lon:next.lon, zoom:Math.max(view.zoom, 2.2) }); moved(); };
  beep();
  if (settings.notify && !state.native && document.hidden && window.Notification?.permission === 'granted') new Notification(next.title, { body: next.body });
};

// Tour: drift between recent events with the panels out of the way.
let touring = null;
function stops() {
  const t = nowS();
  const quakes = (state?.quakes.data || []).filter(q => t - Date.parse(q.time)/1000 < 86400).sort((a, b) => b.mag - a.mag).slice(0, 5);
  return [{ lat:38.3, lon:24.2, zoom:1 },
    ...quakes.map(q => ({ lat:q.lat, lon:q.lon, zoom:2.6, id:q.id })),
    ...(state?.fires.data || []).slice(0, 2).map(f => ({ lat:f.lat, lon:f.lon, zoom:2.6 })),
    ...settings.places.map(p => ({ lat:p.lat, lon:p.lon, zoom:2.6 }))];
}
function endTour() {
  if (!touring) return;
  clearInterval(touring.step); clearInterval(touring.ease); touring = null;
  document.body.classList.remove('tour'); document.exitFullscreen?.().catch(() => {}); moved();
}
function startTour() {
  panel(null); pick(null);
  document.body.classList.add('tour'); document.documentElement.requestFullscreen?.().catch(() => {});
  let i = 0, target = stops()[0];
  touring = {
    step: setInterval(() => { const all = stops(); target = all[++i % all.length]; focus = target.id ?? null; moved(); }, 9000),
    ease: setInterval(() => { for (const k of ['lat', 'lon', 'zoom']) view[k] += (target[k] - view[k])*.04; }, 33),
  };
}
$('tour').onclick = e => { e.stopPropagation(); startTour(); };
addEventListener('keydown', endTour);
addEventListener('pointerdown', endTour, true);
