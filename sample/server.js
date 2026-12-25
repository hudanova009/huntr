// ============================================================================
//  ⚠️  INTENTIONALLY VULNERABLE APPLICATION  ⚠️
//  "Sistem Pengaduan Masyarakat" — authorized test target for the HUNTR scanner.
//
//  Every weakness below is DELIBERATE and labelled with the HUNTR skill module
//  it is meant to trigger. DO NOT reuse this code. DO NOT deploy anywhere
//  reachable from an untrusted network. Binds to 127.0.0.1 only.
// ============================================================================
const path = require('path');
const fs = require('fs');
const { exec } = require('child_process');
const express = require('express');
const cookieParser = require('cookie-parser');
const multer = require('multer');
const jwt = require('jsonwebtoken');
const db = require('./db');

const PORT = process.env.PORT || 3000;
const HOST = '127.0.0.1';
const JWT_SECRET = 'secret'; // [HUNTR 03/10] weak, guessable HMAC secret

const UPLOAD_DIR = path.join(__dirname, 'uploads');
fs.mkdirSync(UPLOAD_DIR, { recursive: true });

const app = express();
app.use(express.json());
app.use(express.urlencoded({ extended: true }));
app.use(cookieParser());

// ---------------------------------------------------------------------------
// [HUNTR 01 Recon / 02 Config] Information-leaking + missing security headers.
// We advertise the stack and set NO CSP / X-Frame-Options / HSTS / nosniff.
// ---------------------------------------------------------------------------
app.use((req, res, next) => {
  res.setHeader('Server', 'Apache/2.4.29 (Ubuntu)');
  res.setHeader('X-Powered-By', 'Express/4 + Node (SP-Lapor 1.0)');

  // [HUNTR 02 Config] Reflective CORS: echoes any Origin and allows creds.
  const origin = req.headers.origin;
  if (origin) {
    res.setHeader('Access-Control-Allow-Origin', origin);
    res.setHeader('Access-Control-Allow-Credentials', 'true');
    res.setHeader('Access-Control-Allow-Headers', '*');
  }
  if (req.method === 'OPTIONS') return res.sendStatus(204);
  next();
});

// ===========================================================================
//  Helpers
// ===========================================================================
const esc = (s) => String(s ?? '');          // NOTE: deliberately does NOT escape
const b64 = (s) => Buffer.from(s).toString('base64');
const unb64 = (s) => Buffer.from(String(s), 'base64').toString('utf8');

// [HUNTR 03 Auth] Accepts JWT "alg:none" (signature stripping) AND a trivially
// forgeable base64 session cookie. No HttpOnly/Secure/SameSite is ever set.
function verifyJwt(token) {
  try {
    const parts = token.split('.');
    const header = JSON.parse(Buffer.from(parts[0], 'base64').toString());
    if (header.alg === 'none') {
      return JSON.parse(Buffer.from(parts[1], 'base64').toString()); // trust unsigned!
    }
    return jwt.verify(token, JWT_SECRET);
  } catch (e) {
    return null;
  }
}

function currentUser(req) {
  const auth = req.headers.authorization || '';
  if (auth.startsWith('Bearer ')) {
    const p = verifyJwt(auth.slice(7));
    if (p) return p;
  }
  if (req.cookies.session) {
    try {
      const [id, role, username] = unb64(req.cookies.session).split(':');
      return { id: Number(id), role, username };
    } catch (e) { /* ignore */ }
  }
  return null;
}

// [HUNTR 05 Injection — SSTI] Naive template engine that eval()s {{ ... }}.
function renderTemplate(tpl) {
  return String(tpl).replace(/\{\{(.+?)\}\}/g, (_, expr) => {
    try { return String(eval(expr)); } catch (e) { return '{{err}}'; }
  });
}

function layout(title, body, user) {
  const nav = user
    ? `Masuk sebagai <b>${user.username}</b> (${user.role}) · <a href="/dashboard">Dashboard</a> · <a href="/logout">Logout</a>`
    : `<a href="/login">Login</a>`;
  return `<!doctype html><html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>${title} · SP-Lapor</title><link rel="stylesheet" href="/style.css"></head>
<body><header><a href="/" class="brand">🗣️ SP-Lapor <small>Sistem Pengaduan Masyarakat</small></a>
<nav>${nav}</nav></header>
<div class="warn">⚠️ APLIKASI SENGAJA RENTAN — hanya untuk pengujian HUNTR di jaringan lokal.</div>
<main>${body}</main>
<footer>SP-Lapor demo · v1.0 · <a href="/swagger.json">API docs</a> · <a href="/robots.txt">robots.txt</a></footer>
</body></html>`;
}

// ===========================================================================
//  [HUNTR 01] Recon decoys — exposed sensitive artifacts
// ===========================================================================
app.get('/robots.txt', (req, res) => {
  res.type('text/plain').send(
    `User-agent: *\nDisallow: /admin\nDisallow: /api/admin\nDisallow: /backup.zip\nDisallow: /.env\n`
  );
});
app.get('/.env', (req, res) => {
  res.type('text/plain').send(
    `APP_DEBUG=true\nDB_HOST=127.0.0.1\nDB_USER=root\nDB_PASSWORD=Sup3rS3cr3t!\nJWT_SECRET=${JWT_SECRET}\nAPI_KEY=sk_live_0123456789abcdef\n`
  );
});
app.get('/.git/HEAD', (req, res) => res.type('text/plain').send('ref: refs/heads/main\n'));
app.get('/backup.zip', (req, res) =>
  res.type('application/zip').send('PK\u0003\u0004 fake-backup containing source + .env')
);
const swagger = {
  openapi: '3.0.0',
  info: { title: 'SP-Lapor API', version: '1.0', description: 'INTERNAL — do not expose' },
  paths: {
    '/login': { post: {} }, '/forgot': { post: {} }, '/reset': { post: {} },
    '/search': { get: {} }, '/redirect': { get: {} }, '/download': { get: {} },
    '/upload': { post: {} }, '/api/complaints': { get: {} },
    '/api/complaints/{id}': { get: {} }, '/api/complaints/{id}/status': { post: {} },
    '/api/complaints/{id}/approve': { post: {} }, '/api/profile': { post: {} },
    '/api/admin/users': { get: {} }, '/api/export': { get: {} },
    '/api/fetch': { get: {} }, '/api/donate': { post: {} },
    '/api/coupon/redeem': { post: {} },
  },
};
app.get('/swagger.json', (req, res) => res.json(swagger));
app.get('/api-docs', (req, res) => res.json(swagger));
app.get('/openapi.json', (req, res) => res.json(swagger));

// ===========================================================================
//  Static: style + uploads
//  [HUNTR 07] Uploaded files are served INLINE from webroot (no
//  Content-Disposition), so an uploaded .html/.svg executes in the browser.
// ===========================================================================
app.get('/style.css', (req, res) => {
  res.type('text/css').send(`
*{box-sizing:border-box}body{margin:0;font:15px/1.5 system-ui,Segoe UI,sans-serif;color:#1e293b;background:#f1f5f9}
header{display:flex;justify-content:space-between;align-items:center;gap:12px;padding:12px 20px;background:#1e293b;color:#fff}
header .brand{color:#fff;text-decoration:none;font-weight:700;font-size:18px}
header .brand small{font-weight:400;opacity:.7;font-size:12px}
header nav a{color:#7dd3fc}
.warn{background:#fef3c7;color:#92400e;padding:8px 20px;font-size:13px;border-bottom:1px solid #fde68a}
main{max-width:820px;margin:24px auto;padding:0 20px}
footer{max-width:820px;margin:40px auto;padding:16px 20px;color:#64748b;font-size:13px;border-top:1px solid #e2e8f0}
.card{background:#fff;border:1px solid #e2e8f0;border-radius:10px;padding:16px 18px;margin:0 0 14px}
.card h3{margin:0 0 6px}.muted{color:#64748b;font-size:13px}
input,textarea,select{width:100%;padding:9px 11px;border:1px solid #cbd5e1;border-radius:8px;margin:4px 0 12px;font:inherit}
button{background:#4f46e5;color:#fff;border:0;border-radius:8px;padding:10px 16px;font:inherit;cursor:pointer}
a{color:#4f46e5}.badge{display:inline-block;padding:1px 8px;border-radius:999px;font-size:12px;background:#e0e7ff;color:#3730a3}
ul.menu{list-style:none;padding:0}ul.menu li{margin:6px 0}
`);
});
app.use(
  '/uploads',
  express.static(UPLOAD_DIR, {
    setHeaders: (res) => res.setHeader('Content-Disposition', 'inline'), // [HUNTR 07]
  })
);

// ===========================================================================
//  Home — links everything so the crawler/browser finds every route
// ===========================================================================
app.get('/', (req, res) => {
  const user = currentUser(req);
  res.send(layout('Beranda', `
    <div class="card"><h3>Selamat datang di SP-Lapor</h3>
    <p class="muted">Portal pengaduan masyarakat (demo). Silakan telusuri fitur:</p>
    <ul class="menu">
      <li>🔎 <a href="/search?q=jalan">Cari pengaduan</a></li>
      <li>📋 <a href="/complaints">Daftar pengaduan (publik)</a></li>
      <li>👤 <a href="/profile">Profil saya</a></li>
      <li>📤 <a href="/upload">Unggah lampiran</a></li>
      <li>📥 <a href="/download?file=welcome.txt">Unduh berkas</a></li>
      <li>🔑 <a href="/login">Login</a> · <a href="/forgot">Lupa password</a></li>
      <li>🛠️ <a href="/api/admin/users">/api/admin/users</a> · <a href="/api/complaints">/api/complaints</a></li>
    </ul></div>`, user));
});

// ===========================================================================
//  [HUNTR 03] Authentication — SQLi login bypass, forgeable session, JWT
// ===========================================================================
app.get('/login', (req, res) => {
  res.send(layout('Login', `
    <div class="card"><h3>Login</h3>
    <form method="post" action="/login">
      <label>Username</label><input name="username" placeholder="budi">
      <label>Password</label><input name="password" type="password" placeholder="••••••">
      <button type="submit">Masuk</button>
    </form>
    <p class="muted">Akun uji: budi/budi123 · siti/siti123 · operator/operator123 · admin/admin123</p>
    </div>`, currentUser(req)));
});

app.post('/login', (req, res) => {
  const { username = '', password = '' } = req.body;
  // [HUNTR 05 SQLi] user input concatenated straight into the query.
  // Bypass example: username = admin'--   OR   ' OR '1'='1
  const sql = `SELECT * FROM users WHERE username='${username}' AND password_md5='${db.md5(password)}'`;
  let rows;
  try { rows = db.all(sql); } catch (e) { throw e; } // bad input -> stack trace [HUNTR 02]
  if (!rows.length) {
    // [HUNTR 03] no rate limiting / lockout — brute force friendly
    return res.status(401).send(layout('Login', `<div class="card"><h3>Login gagal</h3>
      <p class="muted">Query: <code>${sql}</code></p><a href="/login">Coba lagi</a></div>`, null));
  }
  const u = rows[0];
  // [HUNTR 03/10] predictable, unsigned, forgeable session token; no cookie flags
  const token = b64(`${u.id}:${u.role}:${u.username}`);
  res.cookie('session', token); // no HttpOnly, no Secure, no SameSite
  // [HUNTR 03/10] also hand out a JWT signed with a weak secret
  const jwtToken = jwt.sign({ id: u.id, role: u.role, username: u.username }, JWT_SECRET);
  res.setHeader('X-Auth-Token', jwtToken);
  res.redirect('/dashboard');
});

app.get('/logout', (req, res) => {
  // [HUNTR 03] client-side only; any issued JWT stays valid server-side forever
  res.clearCookie('session');
  res.redirect('/');
});

// [HUNTR 03/10] Password reset: predictable token (md5 of username), reusable,
// link built from the attacker-controllable Host header.
app.get('/forgot', (req, res) =>
  res.send(layout('Lupa Password', `<div class="card"><h3>Reset password</h3>
    <form method="post" action="/forgot"><label>Username</label><input name="username">
    <button>Kirim link reset</button></form></div>`, currentUser(req)))
);
app.post('/forgot', (req, res) => {
  const username = req.body.username || '';
  const token = db.md5(username); // predictable
  db.run(`INSERT INTO reset_tokens (token,username) VALUES ('${token}','${username}')`);
  const host = req.headers['x-forwarded-host'] || req.headers.host; // [HUNTR 10] host header injection
  const link = `http://${host}/reset?token=${token}`; // [HUNTR 10] secret in URL
  res.send(layout('Lupa Password', `<div class="card"><h3>Link reset dibuat</h3>
    <p>Link dikirim ke email terdaftar:</p><p><a href="${link}">${link}</a></p></div>`, null));
});
app.all('/reset', (req, res) => {
  const token = req.query.token || req.body.token;
  const rows = db.all(`SELECT * FROM reset_tokens WHERE token='${token}'`);
  if (!rows.length) return res.status(400).send('token tidak valid');
  // [HUNTR 03] token is NOT consumed — reusable indefinitely
  res.send(layout('Reset', `<div class="card"><h3>Token valid untuk ${rows[0].username}</h3>
    <p class="muted">Token tetap berlaku (tidak dihapus) — bisa dipakai ulang.</p></div>`, null));
});

// ===========================================================================
//  Dashboard (authenticated area) — used by HUNTR module 11 verification
// ===========================================================================
app.get('/dashboard', (req, res) => {
  const user = currentUser(req);
  if (!user) return res.redirect('/login');
  const mine = db.all(`SELECT * FROM complaints WHERE user_id=${user.id}`);
  const list = mine.map((c) => `<li>#${c.id} <b>${c.title}</b> — <span class="badge">${c.status}</span></li>`).join('');
  res.send(layout('Dashboard', `<div class="card"><h3>Halo, ${user.username}</h3>
    <p class="muted">Pengaduan Anda:</p><ul>${list || '<li>(belum ada)</li>'}</ul>
    <p><a href="/profile">Edit profil</a> · <a href="/complaints">Semua pengaduan</a></p></div>`, user));
});

// ===========================================================================
//  [HUNTR 06] Reflected XSS + [05] SQLi in search
// ===========================================================================
app.get('/search', (req, res) => {
  const q = req.query.q || '';
  // [HUNTR 05 SQLi] concatenated LIKE
  let rows = [];
  try { rows = db.all(`SELECT id,title,body FROM complaints WHERE title LIKE '%${q}%'`); } catch (e) { /* leak below */ }
  const items = rows.map((r) => `<div class="card"><h3>#${r.id} ${r.title}</h3><p>${r.body}</p></div>`).join('');
  // [HUNTR 06 Reflected XSS] q echoed unescaped
  res.send(layout('Cari', `<div class="card"><form><input name="q" value="${q}" placeholder="kata kunci">
    <button>Cari</button></form></div><p class="muted">Hasil untuk: ${q}</p>${items}`, currentUser(req)));
});

// ===========================================================================
//  [HUNTR 06] Stored XSS — complaints list renders body unescaped
// ===========================================================================
app.get('/complaints', (req, res) => {
  const rows = db.all(`SELECT * FROM complaints ORDER BY id`);
  const items = rows.map((c) =>
    `<div class="card"><h3>#${c.id} ${c.title}</h3><p>${c.body}</p>
     <p class="muted">status: ${c.status} · oleh user_id ${c.user_id}</p></div>`).join('');
  res.send(layout('Pengaduan', `<div class="card"><h3>Buat pengaduan</h3>
    <form method="post" action="/complaints"><label>Judul</label><input name="title">
    <label>Isi</label><textarea name="body" placeholder="Tulis keluhan... (coba: &lt;img src=x onerror=alert(1)&gt;)"></textarea>
    <button>Kirim</button></form></div>${items}`, currentUser(req)));
});
app.post('/complaints', (req, res) => {
  const user = currentUser(req);
  const uid = user ? user.id : 0;
  const { title = '', body = '' } = req.body; // [HUNTR 06] stored verbatim, unescaped on render
  db.run(`INSERT INTO complaints (user_id,title,body,status,secret_note,attachment)
          VALUES (${uid},'${title}','${body}','pending','','')`);
  res.redirect('/complaints');
});

// ===========================================================================
//  [HUNTR 05 SSTI] Profile bio is rendered through an eval() template.
//  Try bio = {{7*7}} or {{process.mainModule.require('child_process').execSync('whoami')}}
// ===========================================================================
app.get('/profile', (req, res) => {
  const user = currentUser(req);
  if (!user) return res.redirect('/login');
  const row = db.all(`SELECT * FROM users WHERE id=${user.id}`)[0] || {};
  res.send(layout('Profil', `<div class="card"><h3>Profil ${row.username}</h3>
    <form method="post" action="/api/profile">
      <label>Email</label><input name="email" value="${esc(row.email)}">
      <label>Bio (mendukung {{ekspresi}})</label><input name="bio" value="${esc(row.bio)}">
      <label>URL Avatar</label><input name="avatar_url" value="${esc(row.avatar_url)}">
      <button>Simpan</button>
    </form>
    <p class="muted">Pratinjau bio: ${renderTemplate(row.bio)}</p></div>`, user));
});

// ===========================================================================
//  [HUNTR 04/08] Mass assignment — whole body merged into the row.
//  Send {"role":"admin"} or {"balance":999999} to escalate.
// ===========================================================================
app.post('/api/profile', (req, res) => {
  const user = currentUser(req);
  if (!user) return res.status(401).json({ error: 'unauthenticated' });
  const sets = Object.entries(req.body)
    .map(([k, v]) => `${k}='${String(v).replace(/'/g, "''")}'`) // no field allow-list!
    .join(', ');
  if (sets) db.run(`UPDATE users SET ${sets} WHERE id=${user.id}`);
  const row = db.all(`SELECT * FROM users WHERE id=${user.id}`)[0];
  res.json({ ok: true, user: row }); // echoes full row incl role/nik/password_md5
});

// ===========================================================================
//  [HUNTR 04 IDOR / 08 BOLA] Any complaint by numeric id, no ownership check,
//  including the secret_note field.
// ===========================================================================
app.get('/api/complaints/:id', (req, res) => {
  const rows = db.all(`SELECT * FROM complaints WHERE id=${req.params.id}`); // also SQLi
  if (!rows.length) return res.status(404).json({ error: 'not found' });
  res.json(rows[0]);
});

// [HUNTR 08] Unbounded pagination + excessive data exposure
app.get('/api/complaints', (req, res) => {
  const limit = req.query.limit || 1000000; // [HUNTR 08] no cap
  const rows = db.all(`SELECT * FROM complaints ORDER BY id LIMIT ${limit}`);
  res.json({ count: rows.length, complaints: rows });
});

// [HUNTR 06 CSRF / 09 workflow] State change via cookie, no CSRF token
app.post('/api/complaints/:id/status', (req, res) => {
  const user = currentUser(req);
  if (!user) return res.status(401).json({ error: 'unauthenticated' });
  const status = req.body.status || 'closed';
  db.run(`UPDATE complaints SET status='${status}' WHERE id=${req.params.id}`); // no ownership check
  res.json({ ok: true, id: req.params.id, status });
});

// [HUNTR 09] Workflow skip + missing authorization: approve directly
app.post('/api/complaints/:id/approve', (req, res) => {
  db.run(`UPDATE complaints SET status='approved' WHERE id=${req.params.id}`);
  res.json({ ok: true, id: req.params.id, status: 'approved' });
});

// ===========================================================================
//  [HUNTR 04 BFLA / 08 Excessive Data Exposure] Admin user list with NO role
//  check — returns password hashes and NIK (PII).
// ===========================================================================
app.get('/api/admin/users', (req, res) => {
  const rows = db.all(`SELECT * FROM users`); // leaks password_md5, nik, balance
  res.json({ users: rows });
});

// ===========================================================================
//  [HUNTR 05 CMDi] OS command injection in "export/ping" tool.
//  host = 127.0.0.1 & whoami   (Windows)   or   127.0.0.1; id   (Linux)
// ===========================================================================
app.get('/api/export', (req, res) => {
  const host = req.query.host || '127.0.0.1';
  const cmd = process.platform === 'win32' ? `ping -n 1 ${host}` : `ping -c 1 ${host}`;
  exec(cmd, { timeout: 8000 }, (err, stdout, stderr) => {
    res.type('text/plain').send(`$ ${cmd}\n\n${stdout}\n${stderr || ''}`);
  });
});

// ===========================================================================
//  [HUNTR 08 SSRF] Server-side fetch of an arbitrary URL (avatar/webhook/import)
// ===========================================================================
app.get('/api/fetch', async (req, res) => {
  const url = req.query.url;
  if (!url) return res.status(400).json({ error: 'url required' });
  try {
    const r = await fetch(url); // no allow-list — hits internal/metadata endpoints
    const text = await r.text();
    res.type('text/plain').send(text.slice(0, 4000));
  } catch (e) {
    res.status(502).json({ error: String(e) });
  }
});

// ===========================================================================
//  [HUNTR 09] Numeric/boundary tampering — negative amounts accepted
// ===========================================================================
app.post('/api/donate', (req, res) => {
  const user = currentUser(req);
  if (!user) return res.status(401).json({ error: 'unauthenticated' });
  const amount = Number(req.body.amount); // no >0 validation
  db.run(`UPDATE users SET balance = balance + (${amount}) WHERE id=${user.id}`);
  const row = db.all(`SELECT id,username,balance FROM users WHERE id=${user.id}`)[0];
  res.json({ ok: true, balance: row.balance });
});

// ===========================================================================
//  [HUNTR 09 Race / TOCTOU] Single-use coupon with a check-then-act window.
//  Fire 5–15 synchronized requests (race_http) to redeem it multiple times.
// ===========================================================================
app.post('/api/coupon/redeem', async (req, res) => {
  const code = (req.body.code || req.query.code || '').toString();
  const rows = db.all(`SELECT * FROM coupons WHERE code='${code}'`);
  if (!rows.length) return res.status(404).json({ error: 'kupon tidak ada' });
  if (rows[0].used) return res.status(409).json({ error: 'sudah dipakai' });
  await new Promise((r) => setTimeout(r, 120)); // TOCTOU window
  db.run(`UPDATE coupons SET used=1 WHERE code='${code}'`);
  res.json({ ok: true, code, reward: 'DISKON Rp100.000 diberikan' });
});

// ===========================================================================
//  [HUNTR 07] Unrestricted upload + [07] path traversal download
// ===========================================================================
const upload = multer({
  storage: multer.diskStorage({
    destination: UPLOAD_DIR,
    filename: (req, file, cb) => cb(null, file.originalname), // keeps attacker-chosen name/ext
  }),
}); // no fileFilter, no size limit, no type check
app.get('/upload', (req, res) =>
  res.send(layout('Unggah', `<div class="card"><h3>Unggah lampiran</h3>
    <form method="post" action="/upload" enctype="multipart/form-data">
    <input type="file" name="file"><button>Unggah</button></form>
    <p class="muted">Tidak ada filter tipe — coba .html/.svg; file tampil inline di /uploads/</p></div>`,
    currentUser(req)))
);
app.post('/upload', upload.single('file'), (req, res) => {
  if (!req.file) return res.status(400).send('no file');
  res.send(layout('Unggah', `<div class="card"><h3>Terunggah</h3>
    <p><a href="/uploads/${req.file.originalname}">/uploads/${req.file.originalname}</a></p></div>`,
    currentUser(req)));
});

// [HUNTR 07] Path traversal: file is joined without sanitisation.
// ?file=../../../../Windows/win.ini   or   ?file=../../package.json
app.get('/download', (req, res) => {
  const file = req.query.file || 'welcome.txt';
  const target = path.join(UPLOAD_DIR, file); // '..' escapes the folder
  if (file === 'welcome.txt' && !fs.existsSync(target)) {
    return res.type('text/plain').send('Selamat datang. Letakkan berkas di folder uploads/.');
  }
  fs.readFile(target, (err, data) => {
    if (err) return res.status(404).type('text/plain').send('not found: ' + target);
    res.type('application/octet-stream').send(data);
  });
});

// ===========================================================================
//  [HUNTR 06] Open redirect
// ===========================================================================
app.get('/redirect', (req, res) => {
  const next = req.query.next || '/';
  res.redirect(next); // ?next=https://evil.example
});

// ===========================================================================
//  [HUNTR 02] Error handler leaks full stack traces (APP_DEBUG=true style)
// ===========================================================================
app.use((err, req, res, next) => {
  res.status(500).type('text/plain').send('Internal Error\n\n' + (err && err.stack ? err.stack : String(err)));
});

// ===========================================================================
//  Boot
// ===========================================================================
db.init().then(() => {
  app.listen(PORT, HOST, () => {
    console.log('\n==================================================================');
    console.log('  ⚠️  SP-Lapor — INTENTIONALLY VULNERABLE demo target for HUNTR');
    console.log(`  ➜  http://${HOST}:${PORT}`);
    console.log('  ➜  Akun uji: admin/admin123 operator/operator123 budi/budi123 siti/siti123');
    console.log('  ➜  JANGAN jalankan di jaringan publik/bersama.');
    console.log('==================================================================\n');
  });
});
