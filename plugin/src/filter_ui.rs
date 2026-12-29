//! Minimal embedded HTTP UI on :8088 for editing include-first + exclude-on-top wildcard
//! filters (`data/filter.txt`) and live-previewing kept vs hidden entities without modifying `jarvisd`.
use jarvis_homeassistant::{
    FilterConfig, HomeAssistant, parse_pattern_lines, read_filter_config, write_filter_config,
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const BIND_ADDR: &str = "0.0.0.0:8088";

const INDEX_HTML: &str = r#"<!doctype html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Фильтр сущностей HA — YaJarvis</title>
<style>
  :root { color-scheme: dark; }
  body { margin:0; font:14px/1.45 system-ui,-apple-system,Segoe UI,Roboto,sans-serif; background:#141210; color:#f2ede8; }
  .wrap { max-width:1040px; margin:0 auto; padding:24px 16px 48px; }
  h1 { font-size:22px; margin:0 0 6px; }
  h2 { font-size:15px; margin:0 0 6px; }
  .sub { color:#a89f96; margin:0 0 14px; font-size:13px; }
  .card { background:#1d1a17; border:1px solid #302a25; border-radius:14px; padding:16px; margin-bottom:16px; }
  .stats { display:flex; gap:10px; flex-wrap:wrap; margin-bottom:14px; }
  .pill { background:#27221e; border:1px solid #3a332c; border-radius:999px; padding:6px 12px; font-size:13px; }
  .pill b { color:#ff9f5a; }
  .pill.ok b { color:#5bd18a; }
  .pill.hid b { color:#f27474; }
  .pill.ctx { border-color:#5b4a2e; background:#252019; }
  .pill.ctx b { color:#ffd166; }
  .pill.ctx.warn { border-color:#8a3b3b; background:#2e1a1a; }
  .pill.ctx.warn b { color:#ff7b7b; }
  .check { display:inline-flex; gap:8px; align-items:center; margin-top:12px; cursor:pointer; font-size:13.5px; user-select:none; }
  .check input { width:16px; height:16px; accent-color:#e07a34; cursor:pointer; }
  .grid { display:grid; grid-template-columns:1fr 1fr; gap:14px; }
  @media (max-width:760px) { .grid { grid-template-columns:1fr; } }
  textarea { width:100%; box-sizing:border-box; min-height:210px; background:#12100e; color:#f5eee6;
    border:1px solid #3a332c; border-radius:10px; padding:12px; font:13px/1.5 ui-monospace,SFMono-Regular,Consolas,monospace; resize:vertical; }
  .hint { color:#9c9288; font-size:12px; margin:6px 0 0; }
  .row { display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-top:12px; }
  button { background:#e07a34; color:#fff; border:0; border-radius:10px; padding:9px 18px; font-weight:600; cursor:pointer; }
  button:hover { background:#eb8944; }
  button.sec { background:#2b2622; color:#e6ded6; border:1px solid #403832; }
  input[type=text], select { background:#12100e; color:#f2ede8; border:1px solid #3a332c; border-radius:9px; padding:8px 10px; font-size:13px; }
  input[type=text] { flex:1; min-width:200px; }
  .msg { font-size:13px; color:#5bd18a; }
  .msg.err { color:#f27474; }
  table { width:100%; border-collapse:collapse; margin-top:12px; font-size:12.5px; }
  th, td { text-align:left; padding:7px 8px; border-bottom:1px solid #2b2622; vertical-align:top; }
  th { color:#a89f96; font-weight:600; }
  .tag { display:inline-block; padding:2px 7px; border-radius:6px; font-size:11px; font-weight:600; }
  .tag.k { background:#173524; color:#69db96; }
  .tag.h { background:#3a1d1d; color:#f28888; }
  code { font-family:ui-monospace,SFMono-Regular,Consolas,monospace; font-size:12px; color:#ffd7b3; }
</style>
</head>
<body>
<div class="wrap">
  <h1>Фильтр сущностей Home Assistant</h1>
  <p class="sub">Сначала работает <b>Include</b> (что оставить), затем поверх него — <b>Exclude</b> (что убрать). По одному wildcard-шаблону на строку: <code>*</code> — любые символы, <code>?</code> — один символ.</p>

  <div class="card">
    <div class="stats">
      <div class="pill">Всего в HA: <b id="s-total">—</b></div>
      <div class="pill ok">Осталось для Джарвиса: <b id="s-kept">—</b></div>
      <div class="pill hid">Скрыто: <b id="s-hidden">—</b></div>
      <div class="pill">Include: <b id="s-inc">—</b></div>
      <div class="pill">Exclude: <b id="s-exc">—</b></div>
      <div class="pill ctx" id="p-ctx">Контекст: <b id="s-ctx">—</b></div>
    </div>

    <div class="grid">
      <div>
        <h2>1. Что включать (Include)</h2>
        <textarea id="includes" spellcheck="false" oninput="debouncedPreview()" placeholder="light.*&#10;switch.*&#10;climate.*&#10;cover.*&#10;vacuum.*&#10;sensor.*temperature*&#10;sensor.*humidity*"></textarea>
        <p class="hint">Если пусто — включаются вообще все сущности. Если указан хотя бы один шаблон — остаются ТОЛЬКО совпадения.</p>
      </div>
      <div>
        <h2>2. Что убрать поверх (Exclude)</h2>
        <textarea id="excludes" spellcheck="false" oninput="debouncedPreview()" placeholder="sensor.*_last_seen&#10;sensor.*_date&#10;sensor.*_slope&#10;sensor.*_press_action*"></textarea>
        <p class="hint">Выкидывает лишнее из того, что прошло список Include.</p>
      </div>
    </div>

    <label class="check">
      <input type="checkbox" id="hide_diag" onchange="preview()">
      Скрывать <b>diagnostic / config</b> сущности (<code>entity_category</code>) — убирает <code>last_seen</code>, <code>ssid</code>, <code>linkquality</code>, <code>backup_size</code> и т.п.
    </label>

    <div class="row">
      <button onclick="save()">Сохранить и применить</button>
      <button class="sec" onclick="loadAll()">Обновить</button>
      <span id="msg" class="msg"></span>
    </div>
  </div>

  <div class="card">
    <div class="row" style="margin-top:0">
      <input type="text" id="q" placeholder="Поиск по entity_id, имени или комнате (например: гостиная, temp)..." oninput="debouncedPreview()">
      <select id="mode" onchange="preview()">
        <option value="kept">Только оставленные</option>
        <option value="hidden">Только скрытые</option>
        <option value="all">Все сущности</option>
      </select>
    </div>
    <table>
      <thead><tr><th>Статус</th><th>entity_id</th><th>Имя</th><th>Комната</th><th>Состояние</th><th>Причина</th></tr></thead>
      <tbody id="rows"><tr><td colspan="6" style="color:#a89f96">Загрузка...</td></tr></tbody>
    </table>
    <p class="sub" style="margin:10px 0 0">Показывается до 100 первых совпадений из кэша плагина.</p>
  </div>
</div>
<script>
let t=null;
function debouncedPreview(){ clearTimeout(t); t=setTimeout(preview,220); }
function esc(s){ return String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c])); }
async function loadFilter(){
  const r = await fetch('/api/filter');
  const d = await r.json();
  document.getElementById('includes').value = d.includes || '';
  document.getElementById('excludes').value = d.excludes || '';
  document.getElementById('hide_diag').checked = d.hide_diag !== false;
}
function fmtBytes(n){ return n >= 1024 ? (n/1024).toFixed(1) + ' КБ' : n + ' Б'; }
async function preview(){
  const payload = {
    q: document.getElementById('q').value || '',
    mode: document.getElementById('mode').value || 'kept',
    includes: document.getElementById('includes').value,
    excludes: document.getElementById('excludes').value,
    hide_diag: document.getElementById('hide_diag').checked
  };
  const r = await fetch('/api/preview', { method:'POST', headers:{'Content-Type':'application/json; charset=utf-8'}, body: JSON.stringify(payload) });
  const d = await r.json();
  document.getElementById('s-total').textContent = d.total;
  document.getElementById('s-kept').textContent = d.kept;
  document.getElementById('s-hidden').textContent = d.hidden;
  document.getElementById('s-inc').textContent = d.includes ?? 0;
  document.getElementById('s-exc').textContent = d.excludes ?? 0;
  const ctxEl = document.getElementById('s-ctx');
  const ctxPill = document.getElementById('p-ctx');
  if (d.context_entities !== undefined) {
    const trunc = d.context_truncated ? ` ⚠ обрезано из ${d.context_candidates}` : '';
    ctxEl.textContent = `${fmtBytes(d.context_bytes)} · ${d.context_chars} симв. · ~${d.context_tokens} ток. · ${d.context_entities}/${d.max_entities}${trunc}`;
    ctxPill.classList.toggle('warn', !!d.context_truncated);
  }
  const tb = document.getElementById('rows');
  if(!d.connected && d.total === 0){
    tb.innerHTML = '<tr><td colspan="6" style="color:#a89f96">Кэш HA пока пуст — подожди пару секунд после старта плагина.</td></tr>';
    return;
  }
  if(!d.items.length){
    tb.innerHTML = '<tr><td colspan="6" style="color:#a89f96">Совпадений нет.</td></tr>';
    return;
  }
  tb.innerHTML = d.items.map(it => {
    const tag = it.hidden ? '<span class="tag h">скрыто</span>' : '<span class="tag k">активно</span>';
    const note = it.hidden ? it.reason : (it.matched_include ? `include: ${it.matched_include}` : '');
    return `<tr><td>${tag}</td><td><code>${esc(it.entity_id)}</code></td><td>${esc(it.name)}</td><td>${esc(it.area)}</td><td>${esc(it.state)}</td><td style="color:#a89f96">${esc(note)}</td></tr>`;
  }).join('');
}
async function save(){
  const msg = document.getElementById('msg');
  msg.className='msg'; msg.textContent='Сохраняю...';
  const payload = {
    includes: document.getElementById('includes').value,
    excludes: document.getElementById('excludes').value,
    hide_diag: document.getElementById('hide_diag').checked
  };
  const r = await fetch('/api/filter', { method:'POST', headers:{'Content-Type':'application/json; charset=utf-8'}, body: JSON.stringify(payload) });
  const d = await r.json();
  if(!r.ok){ msg.className='msg err'; msg.textContent=d.error || 'Ошибка'; return; }
  msg.textContent = 'Сохранено и применено';
  await preview();
}
async function loadAll(){ await loadFilter(); await preview(); }
loadAll();
</script>
</body>
</html>
"#;

pub fn spawn(ha: Arc<HomeAssistant>) {
    tokio::spawn(async move {
        let listener = match TcpListener::bind(BIND_ADDR).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("ha-filter-ui: не удалось занять {BIND_ADDR}: {e}");
                return;
            }
        };
        eprintln!("ha-filter-ui: http://{BIND_ADDR}");
        loop {
            let Ok((stream, _)) = listener.accept().await else { continue };
            let ha = ha.clone();
            tokio::spawn(async move {
                let _ = handle(stream, ha).await;
            });
        }
    });
}

fn decode_query(raw: &str) -> String {
    let mut out = Vec::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < b.len() => {
                if let Ok(s) = std::str::from_utf8(&b[i + 1..i + 3])
                    && let Ok(v) = u8::from_str_radix(s, 16)
                {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            c => { out.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_param(query: &str, key: &str) -> String {
    for part in query.split('&') {
        if let Some((k, v)) = part.split_once('=')
            && k == key
        {
            return decode_query(v);
        }
    }
    String::new()
}

async fn write_resp(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    let _ = stream.shutdown().await;
    Ok(())
}

async fn handle(mut stream: TcpStream, ha: Arc<HomeAssistant>) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 { return Ok(()); }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 65536 {
            return write_resp(&mut stream, "413 Payload Too Large", "text/plain", b"too large").await;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let content_len = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
        })
        .unwrap_or(0)
        .min(256 * 1024);

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut chunk).await?;
        if n == 0 { break; }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_len);

    match (method, path) {
        ("GET", "/") => write_resp(&mut stream, "200 OK", "text/html; charset=utf-8", INDEX_HTML.as_bytes()).await,
        ("GET", "/api/filter") => {
            let (includes, excludes, hide_diag) = read_filter_config();
            let out = serde_json::to_vec(&json!({"ok": true, "includes": includes, "excludes": excludes, "hide_diag": hide_diag})).unwrap_or_default();
            write_resp(&mut stream, "200 OK", "application/json; charset=utf-8", &out).await
        }
        ("POST", "/api/filter") => {
            let parsed: Result<Value, _> = serde_json::from_slice(&body);
            let res = match parsed {
                Ok(v) => {
                    let inc = v["includes"].as_str().unwrap_or("");
                    let exc = v["excludes"].as_str().unwrap_or("");
                    let hide_diag = v["hide_diag"].as_bool().unwrap_or(true);
                    write_filter_config(inc, exc, hide_diag)
                }
                Err(e) => Err(format!("Неверный JSON: {e}")),
            };
            match res {
                Ok(()) => {
                    let out = serde_json::to_vec(&json!({"ok": true})).unwrap_or_default();
                    write_resp(&mut stream, "200 OK", "application/json; charset=utf-8", &out).await
                }
                Err(e) => {
                    let out = serde_json::to_vec(&json!({"ok": false, "error": e})).unwrap_or_default();
                    write_resp(&mut stream, "400 Bad Request", "application/json; charset=utf-8", &out).await
                }
            }
        }
        ("GET", "/api/preview") => {
            let q = parse_query_param(query, "q");
            let mode = parse_query_param(query, "mode");
            let out = serde_json::to_vec(&ha.filter_preview(&q, &mode)).unwrap_or_default();
            write_resp(&mut stream, "200 OK", "application/json; charset=utf-8", &out).await
        }
        ("POST", "/api/preview") => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let q = v["q"].as_str().unwrap_or("");
            let mode = v["mode"].as_str().unwrap_or("kept");
            let draft = FilterConfig {
                includes: parse_pattern_lines(v["includes"].as_str().unwrap_or("")),
                excludes: parse_pattern_lines(v["excludes"].as_str().unwrap_or("")),
                hide_diag: v["hide_diag"].as_bool().unwrap_or(true),
            };
            let out = serde_json::to_vec(&ha.filter_preview_with(q, mode, Some(draft))).unwrap_or_default();
            write_resp(&mut stream, "200 OK", "application/json; charset=utf-8", &out).await
        }
        _ => write_resp(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"not found").await,
    }
}
