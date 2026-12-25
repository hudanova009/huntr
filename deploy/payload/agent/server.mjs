import http from 'node:http';
import fs from 'node:fs';
import { chromium } from 'playwright-core';

const PORT = Number(process.env.HUNTR_BROWSER_PORT || 8789);
const HOST = '127.0.0.1';
const VIEWPORT = { width: 1280, height: 800 };
// Nothing in the test browser may open HUNTR's own pages: a link on the tested site could lead there.
const OWN_PORTS = (process.env.HUNTR_OWN_PORTS || '8787,8788,8789').split(',');
const AVOID_HUNTR = `--host-resolver-rules=${OWN_PORTS.flatMap((port) =>
  ['localhost', '*.localhost', '127.0.0.1', '[::1]'].map((host) => `MAP ${host}:${port} ~NOTFOUND`),
).join(',')}`;

function detectExecutable() {
  if (process.env.HUNTR_BROWSER_EXE && fs.existsSync(process.env.HUNTR_BROWSER_EXE)) {
    return process.env.HUNTR_BROWSER_EXE;
  }
  const candidates = [
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    '/usr/bin/google-chrome',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ];
  for (const p of candidates) {
    if (fs.existsSync(p)) return p;
  }
  return undefined;
}

let headlessBrowserPromise = null;
let headedBrowserPromise = null;
const sessions = new Map(); // taskId -> { context, page, actions, network, screenshotB64, takeover, headed, url, title }

async function getBrowser(headed = false) {
  const executablePath = detectExecutable();
  if (headed) {
    if (headedBrowserPromise) {
      try {
        const b = await headedBrowserPromise;
        if (b.isConnected()) return b;
      } catch {
        headedBrowserPromise = null;
      }
    }
    headedBrowserPromise = chromium.launch({
      headless: false,
      executablePath,
      args: [AVOID_HUNTR, '--no-first-run', '--disable-dev-shm-usage', `--window-size=${VIEWPORT.width},${VIEWPORT.height + 90}`],
    });
    const b = await headedBrowserPromise;
    b.on('disconnected', () => {
      headedBrowserPromise = null;
      for (const [k, s] of sessions.entries()) {
        if (s.headed) sessions.delete(k);
      }
    });
    return b;
  }

  if (headlessBrowserPromise) {
    try {
      const b = await headlessBrowserPromise;
      if (b.isConnected()) return b;
    } catch {
      headlessBrowserPromise = null;
    }
  }
  headlessBrowserPromise = chromium.launch({
    headless: true,
    executablePath,
    args: [AVOID_HUNTR, '--disable-gpu', '--no-first-run', '--disable-dev-shm-usage'],
  });
  return headlessBrowserPromise;
}

function attachNetworkListener(page, state) {
  page.on('response', async (resp) => {
    try {
      const req = resp.request();
      const rt = req.resourceType();
      if (rt === 'xhr' || rt === 'fetch' || rt === 'document') {
        state.network.push({
          method: req.method(),
          url: req.url(),
          body: req.postData(), // may hold a password: only for /requests
          status: resp.status(),
          resource_type: rt,
          at: new Date().toISOString(),
        });
        if (state.network.length > 500) state.network.shift();
      }
    } catch {
      // ignore closed page
    }
  });
}

async function createSession(key, headed = false, prevState = null) {
  const browser = await getBrowser(headed);
  const context = await browser.newContext({
    viewport: VIEWPORT,
    ignoreHTTPSErrors: true,
  });

  if (prevState) {
    try {
      const cookies = await prevState.context.cookies();
      if (cookies.length > 0) await context.addCookies(cookies);
    } catch {
      // ignore cookie copy failure
    }
  }

  const page = await context.newPage();
  const state = {
    context,
    page,
    actions: prevState ? [...prevState.actions] : [],
    network: prevState ? [...prevState.network] : [],
    screenshotB64: prevState?.screenshotB64 || '',
    takeover: prevState ? prevState.takeover : false,
    headed,
    url: prevState?.url || 'about:blank',
    title: prevState?.title || '',
  };

  attachNetworkListener(page, state);
  sessions.set(key, state);

  if (prevState?.url && prevState.url !== 'about:blank') {
    try {
      await page.goto(prevState.url, { waitUntil: 'domcontentloaded', timeout: 20000 });
      await page.waitForTimeout(500);
    } catch {
      // ignore reload failure
    }
  }
  if (headed) {
    try {
      await page.bringToFront();
    } catch {
      // ignore
    }
  }
  await captureFrame(state);

  if (prevState) {
    try {
      await prevState.context.close();
    } catch {
      // ignore
    }
  }
  return state;
}

/** Picture of a page in a fresh context: no cookies, and no scan session is touched. */
async function capturePage(target) {
  if (!/^https?:\/\//i.test(target)) throw new Error('only http and https pages can be captured');
  const browser = await getBrowser(false);
  const context = await browser.newContext({ viewport: VIEWPORT, ignoreHTTPSErrors: true, acceptDownloads: false });
  try {
    const page = await context.newPage();
    await page.goto(target, { waitUntil: 'domcontentloaded', timeout: 18000 });
    // Late images and scripts are nice to have, not a reason to fail.
    await page.waitForLoadState('networkidle', { timeout: 3000 }).catch(() => {});
    const png = await page.screenshot({ type: 'png', fullPage: false, timeout: 4000 });
    return png.toString('base64');
  } finally {
    await context.close().catch(() => {});
  }
}

async function getSession(taskId) {
  const key = String(taskId || 'default');
  const existing = sessions.get(key);
  if (existing) {
    try {
      if (!existing.page.isClosed()) return existing;
    } catch {
      // recreate below
    }
    sessions.delete(key);
  }
  return createSession(key, false, null);
}

function logAction(st, action, detail) {
  st.actions.unshift({ action, detail, at: new Date().toISOString() });
  if (st.actions.length > 50) st.actions.pop();
}

async function captureFrame(st) {
  try {
    if (st.page.isClosed()) return;
    const buf = await st.page.screenshot({ type: 'png', fullPage: false });
    st.screenshotB64 = buf.toString('base64');
    st.url = st.page.url();
    st.title = await st.page.title();
  } catch {
    // ignore transient screenshot failure
  }
}

function serializeState(st) {
  return {
    active: true,
    url: st.url,
    title: st.title,
    takeover: st.takeover,
    headed: Boolean(st.headed),
    actions: st.actions,
    network: st.network.slice(-30).map(({ body, ...shown }) => shown),
    screenshot_b64: st.screenshotB64,
  };
}

async function buildSnapshot(st) {
  const items = await st.page.evaluate(() => {
    const selectors = 'a[href], button, input, select, textarea, [role="button"], [role="link"], [onclick]';
    const nodes = Array.from(document.querySelectorAll(selectors));
    const out = [];
    let idx = 1;
    for (const el of nodes) {
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      const tag = el.tagName.toLowerCase();
      const type = el.getAttribute('type') || '';
      const name = el.getAttribute('name') || '';
      const id = el.getAttribute('id') || '';
      const placeholder = el.getAttribute('placeholder') || '';
      const href = el.getAttribute('href') || '';
      const text = (el.innerText || el.value || el.getAttribute('aria-label') || '').trim().replace(/\s+/g, ' ').slice(0, 80);
      const ref = `e${idx++}`;
      el.setAttribute('data-huntr-ref', ref);
      out.push({ ref, tag, type, name, id, placeholder, href, text });
      if (out.length >= 60) break;
    }
    const visibleText = (document.body?.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 1500);
    return { elements: out, visibleText };
  });
  await captureFrame(st);
  return {
    url: st.url,
    title: st.title,
    elements: items.elements,
    visible_text: items.visibleText,
  };
}

function readJson(req) {
  return new Promise((resolve, reject) => {
    let raw = '';
    req.on('data', (c) => {
      raw += c;
      if (raw.length > 2 * 1024 * 1024) reject(new Error('body too large'));
    });
    req.on('end', () => {
      try {
        resolve(raw ? JSON.parse(raw) : {});
      } catch (e) {
        reject(e);
      }
    });
  });
}

function sendJson(res, status, obj) {
  const body = JSON.stringify(obj);
  res.writeHead(status, { 'Content-Type': 'application/json' });
  res.end(body);
}

const server = http.createServer(async (req, res) => {
  try {
    const url = new URL(req.url || '/', `http://${HOST}:${PORT}`);
    if (req.method === 'GET' && url.pathname === '/health') {
      return sendJson(res, 200, { ok: true, executable: detectExecutable() || 'bundled' });
    }
    if (req.method === 'GET' && url.pathname === '/state') {
      const taskId = url.searchParams.get('task_id') || 'default';
      const st = sessions.get(String(taskId));
      if (!st || st.page.isClosed()) {
        return sendJson(res, 200, {
          active: false,
          url: 'about:blank',
          title: '',
          takeover: false,
          headed: false,
          actions: [],
          network: [],
          screenshot_b64: '',
        });
      }
      if (url.searchParams.get('refresh') === '1') {
        await captureFrame(st);
      }
      return sendJson(res, 200, serializeState(st));
    }

    if (req.method === 'GET' && url.pathname === '/requests') {
      const st = sessions.get(url.searchParams.get('task_id') || 'default');
      return sendJson(res, 200, { requests: st ? st.network : [] });
    }

    if (req.method !== 'POST') return sendJson(res, 405, { error: 'method not allowed' });
    const body = await readJson(req);
    if (url.pathname === '/capture') {
      return sendJson(res, 200, { screenshot_b64: await capturePage(String(body.url || '')) });
    }

    const taskId = body.task_id ?? 'default';
    const isOperator = Boolean(body.operator);

    if (url.pathname === '/takeover') {
      const st = await getSession(taskId);
      st.takeover = Boolean(body.takeover);
      logAction(st, st.takeover ? 'human_takeover' : 'human_giveback', '');
      await captureFrame(st);
      return sendJson(res, 200, { ok: true, ...serializeState(st) });
    }

    if (url.pathname === '/headed') {
      const wantHeaded = Boolean(body.headed);
      const key = String(taskId);
      const prev = sessions.get(key) || null;
      const st = await createSession(key, wantHeaded, prev);
      if (wantHeaded) st.takeover = true;
      logAction(st, wantHeaded ? 'window_open' : 'window_close', '');
      return sendJson(res, 200, { ok: true, ...serializeState(st) });
    }

    const st = await getSession(taskId);

    // Human interactive mouse/keyboard/scroll/navigation controls (ALWAYS allowed during Take-Over!)
    if (url.pathname === '/interact') {
      const kind = String(body.kind || '');
      if (kind === 'click') {
        const x = Math.max(0, Math.min(VIEWPORT.width, Number(body.x || 0)));
        const y = Math.max(0, Math.min(VIEWPORT.height, Number(body.y || 0)));
        await st.page.mouse.click(x, y);
        await st.page.waitForTimeout(400);
        logAction(st, 'human_click', `(${Math.round(x)}, ${Math.round(y)})`);
      } else if (kind === 'type') {
        const text = String(body.text || '');
        if (text) {
          await st.page.keyboard.type(text, { delay: 12 });
          await st.page.waitForTimeout(200);
          logAction(st, 'human_type', body.secret ? '***' : text.slice(0, 40));
        }
      } else if (kind === 'key') {
        const keyName = String(body.key || 'Enter');
        await st.page.keyboard.press(keyName);
        await st.page.waitForTimeout(350);
        logAction(st, 'human_key', keyName);
      } else if (kind === 'scroll') {
        const deltaY = Number(body.delta_y || 300);
        await st.page.mouse.wheel(0, deltaY);
        await st.page.waitForTimeout(250);
      } else if (kind === 'back') {
        await st.page.goBack({ waitUntil: 'domcontentloaded', timeout: 10000 }).catch(() => {});
        await st.page.waitForTimeout(350);
        logAction(st, 'human_nav', 'Back');
      } else if (kind === 'forward') {
        await st.page.goForward({ waitUntil: 'domcontentloaded', timeout: 10000 }).catch(() => {});
        await st.page.waitForTimeout(350);
        logAction(st, 'human_nav', 'Forward');
      } else if (kind === 'reload') {
        await st.page.reload({ waitUntil: 'domcontentloaded', timeout: 15000 }).catch(() => {});
        await st.page.waitForTimeout(450);
        logAction(st, 'human_nav', 'Reload');
      } else {
        return sendJson(res, 400, { error: `unknown interact kind '${kind}'` });
      }
      await captureFrame(st);
      return sendJson(res, 200, serializeState(st));
    }

    if (st.takeover && !isOperator && url.pathname !== '/screenshot' && url.pathname !== '/snapshot') {
      return sendJson(res, 423, { error: 'Browser is currently under operator Take-Over hold' });
    }

    if (url.pathname === '/navigate') {
      const target = String(body.url || '');
      await st.page.goto(target, { waitUntil: 'domcontentloaded', timeout: 25000 });
      await st.page.waitForTimeout(700);
      logAction(st, isOperator ? 'human_nav' : 'navigate', target);
      const snap = await buildSnapshot(st);
      const cookies = await st.context.cookies();
      return sendJson(res, 200, {
        ...snap,
        ...serializeState(st),
        cookies: cookies.map((c) => ({
          name: c.name,
          value: c.value,
          domain: c.domain,
          httpOnly: c.httpOnly,
          secure: c.secure,
          sameSite: c.sameSite,
        })),
        recent_network: st.network.slice(-15),
      });
    }

    if (url.pathname === '/snapshot') {
      const snap = await buildSnapshot(st);
      return sendJson(res, 200, { ...snap, recent_network: st.network.slice(-15) });
    }

    if (url.pathname === '/click') {
      const ref = String(body.ref || '');
      const loc = st.page.locator(`[data-huntr-ref="${ref}"]`).first();
      await loc.click({ timeout: 10000 });
      await st.page.waitForTimeout(900);
      logAction(st, 'click', ref);
      const snap = await buildSnapshot(st);
      const cookies = await st.context.cookies();
      return sendJson(res, 200, {
        ...snap,
        cookies: cookies.map((c) => ({
          name: c.name,
          value: c.value,
          domain: c.domain,
          httpOnly: c.httpOnly,
          secure: c.secure,
          sameSite: c.sameSite,
        })),
        recent_network: st.network.slice(-15),
      });
    }

    if (url.pathname === '/fill') {
      const ref = String(body.ref || '');
      const value = String(body.value || '');
      const loc = st.page.locator(`[data-huntr-ref="${ref}"]`).first();
      await loc.fill(value, { timeout: 10000 });
      logAction(st, 'fill', `${ref} = ${body.secret ? '***' : value.slice(0, 40)}`);
      await captureFrame(st);
      return sendJson(res, 200, { ok: true, ref, url: st.url });
    }

    if (url.pathname === '/cookies') {
      const cookies = await st.context.cookies();
      const storage = await st.page
        .evaluate(() => {
          const ls = {};
          for (let i = 0; i < localStorage.length; i++) {
            const k = localStorage.key(i);
            if (k) ls[k] = String(localStorage.getItem(k) || '').slice(0, 500);
          }
          return ls;
        })
        .catch(() => ({}));
      return sendJson(res, 200, { cookies, local_storage: storage, recent_network: st.network.slice(-25) });
    }

    if (url.pathname === '/screenshot') {
      await captureFrame(st);
      return sendJson(res, 200, serializeState(st));
    }

    return sendJson(res, 404, { error: 'unknown route' });
  } catch (err) {
    return sendJson(res, 500, { error: err?.message || String(err) });
  }
});

server.listen(PORT, HOST, () => {
  console.log(`[browser-agent] listening on http://${HOST}:${PORT} (exe=${detectExecutable() || 'bundled'})`);
});
