/** Indonesian texts. `en.ts` must have exactly the same keys. */
export const id = {
  app: { title: 'HAVEN — Uji Keamanan Website', tagline: 'Uji keamanan website' },
  common: {
    cancel: 'Batal',
    close: 'Tutup',
    save: 'Simpan',
    delete: 'Hapus',
    retry: 'Coba lagi',
    loading: 'Memuat…',
  },
  errors: {
    offline: 'HAVEN tidak bisa dihubungi. Pastikan masih berjalan.',
    unknown: (status: number) => `Permintaan gagal (kode ${status}).`,
  },
  topbar: {
    home: 'Beranda',
    settings: 'Pengaturan',
    aiMissing: 'AI belum diatur',
    toLight: 'Pakai tema terang',
    toDark: 'Pakai tema gelap',
  },
  severity: { critical: 'Kritis', high: 'Tinggi', medium: 'Sedang', low: 'Rendah', info: 'Info' },
  findingStatus: {
    open: 'Terbuka',
    confirmed: 'Dikonfirmasi',
    fixed: 'Sudah diperbaiki',
    false_positive: 'Bukan celah',
    duplicate: 'Duplikat',
    ignored: 'Diabaikan',
  },
  patchStatus: {
    proposed: 'Menunggu keputusan',
    applied: 'Diterapkan',
    verified_fixed: 'Terbukti tertutup',
    rejected: 'Ditolak',
    rolled_back: 'Dibatalkan',
  },
  scanStatus: {
    open: 'Belum dimulai',
    running: 'Berjalan',
    paused: 'Dijeda',
    verifying: 'Memverifikasi',
    achieved: 'Selesai',
    failed: 'Gagal',
    cancelled: 'Dibatalkan',
  },
  time: {
    now: 'baru saja',
    minutes: (n: number) => `${n} menit lalu`,
    hours: (n: number) => `${n} jam lalu`,
    days: (n: number) => `${n} hari lalu`,
  },
};

export type Dict = typeof id;
