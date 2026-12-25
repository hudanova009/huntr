// ============================================================================
//  db.js — in-memory SQLite (via sql.js / WASM, no native build needed)
//  Seeded fresh on every start. Passwords are stored as UNSALTED MD5 on
//  purpose (HAVEN module 10 — Cryptography). Numeric IDs are sequential on
//  purpose (IDOR / predictable identifiers).
// ============================================================================
const path = require('path');
const crypto = require('crypto');
const initSqlJs = require('sql.js');

const md5 = (s) => crypto.createHash('md5').update(String(s)).digest('hex');

let db = null;

// Run a raw query string and return rows as an array of plain objects.
// NOTE: callers concatenate user input into `sql` on purpose — this is the
// SQL-injection surface. Do not "fix" this; it is the demo.
function all(sql) {
  const res = db.exec(sql);
  if (!res.length) return [];
  const { columns, values } = res[0];
  return values.map((row) => Object.fromEntries(row.map((v, i) => [columns[i], v])));
}

function run(sql) {
  db.run(sql);
}

async function init() {
  const SQL = await initSqlJs({
    locateFile: (f) => path.join(__dirname, 'node_modules', 'sql.js', 'dist', f),
  });
  db = new SQL.Database();

  db.run(`
    CREATE TABLE users (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      username TEXT, password_md5 TEXT, role TEXT,
      nik TEXT, email TEXT, bio TEXT, avatar_url TEXT, balance INTEGER
    );
    CREATE TABLE complaints (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      user_id INTEGER, title TEXT, body TEXT, status TEXT,
      secret_note TEXT, attachment TEXT
    );
    CREATE TABLE coupons (code TEXT PRIMARY KEY, used INTEGER);
    CREATE TABLE reset_tokens (token TEXT, username TEXT);
  `);

  // --- Seed users (test accounts documented in README) ---
  const users = [
    ['admin',    'admin123',    'admin',    '3509010101800001', 'admin@lapor.test',    'Administrator sistem', '', 0],
    ['operator', 'operator123', 'operator', '3509010202850002', 'operator@lapor.test', 'Operator pengaduan',   '', 0],
    ['budi',     'budi123',     'user',     '3509011203900003', 'budi@warga.test',     'Warga Dusun Krajan',   '', 50000],
    ['siti',     'siti123',     'user',     '3509015504920004', 'siti@warga.test',     'Warga Dusun Tegalsari', '', 75000],
  ];
  for (const [u, p, r, nik, email, bio, av, bal] of users) {
    run(`INSERT INTO users (username,password_md5,role,nik,email,bio,avatar_url,balance)
         VALUES ('${u}','${md5(p)}','${r}','${nik}','${email}','${bio}','${av}',${bal})`);
  }

  // --- Seed complaints (some belong to budi=3, some to siti=4) ---
  const complaints = [
    [3, 'Jalan rusak di Krajan',       'Mohon diperbaiki jalan berlubang depan balai desa.', 'pending',  'Internal: eskalasi ke PU'],
    [3, 'Lampu jalan mati',            'Lampu PJU sepanjang Jl. Melati mati total 2 minggu.', 'approved', 'Internal: sudah dijadwalkan'],
    [4, 'Sampah menumpuk',             'TPS liar di belakang pasar makin membesar.',          'pending',  'Internal: perlu survey'],
    [4, 'Data pribadi saya (RAHASIA)', 'Nomor rekening dan KK saya ada di lampiran.',         'closed',   'Internal: berisi PII sensitif'],
  ];
  for (const [uid, title, body, status, note] of complaints) {
    run(`INSERT INTO complaints (user_id,title,body,status,secret_note,attachment)
         VALUES (${uid},'${title}','${body}','${status}','${note}','')`);
  }

  // --- Seed a single-use coupon (race-condition target) ---
  run(`INSERT INTO coupons (code,used) VALUES ('DISKON100',0)`);

  return db;
}

module.exports = { init, all, run, md5 };
