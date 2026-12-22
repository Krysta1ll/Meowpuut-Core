// Writes the sprites of presets/canvas/flappy_cat.meow: the two 字景 pixel cats in the poses the game needs, and its parcels.
// node scripts/box-hop-sprites.js <folder with zijing-cats.js and skins-2027/像素貓> replaces the block between the two marker lines.
'use strict';
const fs = require('fs'), path = require('path'), vm = require('vm');
const art = process.argv[2], cart = path.join(__dirname, '../crates/meowpuut-script/presets/canvas/flappy_cat.meow');
const code = ['zijing-cats.js', 'skins-2027/像素貓/pixelcats.js'].map((f) => fs.readFileSync(path.join(art, f), 'utf8')).join('\n');
const ctx = {};
vm.createContext(ctx);
vm.runInContext(code + '\n;globalThis.PC = PIXELCATS;', ctx);
const PC = ctx.PC, P = PC.POSE, out = [], KEYS = '123456789abcdef';

const emit = (name, w, h, at) => {
  const rows = [], pal = [];
  for (let y = 0; y < h; y++) {
    let row = '';
    for (let x = 0; x < w; x++) {
      const c = at(x, y);
      if (!c) { row += '.'; continue; }
      if (!pal.includes(c)) pal.push(c);
      row += KEYS[pal.indexOf(c)];
    }
    rows.push('  ' + row);
  }
  if (pal.length > 15 || w > 32 || h > 32) throw new Error(`${name}: ${w}x${h}, ${pal.length} colours`);
  out.push(`sprite ${name} ${w}x${h} [${pal.join(', ')}] {`, ...rows, '}');
};

// ---- Cats. The feet are at (0, 0); a pose wider than 32 cells becomes two sprites, a and b.
const S = 96, C = 48;
const hex = (c) => (c.length === 4 ? '#' + [...c.slice(1)].map((x) => x + x).join('') : c).toUpperCase();
const places = {};
const cat = (name, who, pose, o) => {
  const m = new Map();
  const g = { fillStyle: '', fillRect(x, y, w, h) { for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) m.set((y + j) * S + x + i, hex(this.fillStyle)); } };
  PC.draw(g, who, { ...pose, x: C, y: C + 20 }, { light: { to: [-0.6, -0.8], c: '#faefd6' }, t: 0, ...o });
  let x0 = S, y0 = S, x1 = 0, y1 = 0;
  for (const k of m.keys()) { const x = k % S, y = (k - x) / S; x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
  const w = x1 - x0 + 1, h = y1 - y0 + 1, at = (x, y) => m.get((y0 + y) * S + x0 + x);
  const put = (n, from, width) => { emit(n, width, h, (x, y) => at(from + x, y)); places[n] = [x0 + from + width / 2 - C, y0 + h / 2 - C - 20]; };
  if (w <= 32) put(name, 0, w);
  else { const half = Math.ceil(w / 2); put(name + 'A', 0, half); put(name + 'B', half, w - half); }
};
cat('fly0', 'mimi', P.glide(0.1), { wind: 0.9, t: 0.1 });
cat('fly1', 'mimi', P.glide(0.55), { wind: 0.7, t: 0.45 });
cat('glee', 'mimi', P.glide(0.1), { wind: 0.9, t: 0.1, face: 'happy' });
cat('hop', 'mimi', PC.mix(P.pounce(1.56), P.glide(0), 0.15), { wind: 0.3 });
cat('fall', 'mimi', P.paddle(0.35), { wind: -0.9, face: 'wide' });
cat('ouch', 'mimi', { ...P.tumble(0), rot: 0.9 }, { wind: -0.5, face: 'wide' });
cat('peek0', 'mimi', P.ride(0), { face: 'wide' });
cat('peek1', 'mimi', P.ride(0), { face: 'blink' });
for (let i = 0; i < 4; i++) cat('run' + i, 'momo', P.run((i / 4) * (Math.PI * 2 / 13)), { wind: 0.5, t: i / 9, face: i ? undefined : 'happy' });
cat('sit0', 'momo', P.sit(0), {});
cat('sit1', 'momo', P.sit(0), { face: 'blink' });
cat('cheer', 'momo', P.cheer(0.3), { face: 'love' });

// ---- Parcels, 24 cells wide.
const K = { line: '#5E3A24', rim: '#EBC592', lit: '#D9A56C', base: '#C98F56', shade: '#AD7443', deep: '#8F5F3B', tape: '#EAD6A6', tape2: '#D2B67C', paper: '#FAEFD6', ink: '#3A3650', red: '#E2573A', red2: '#A8372F', dark: '#2B2030', eye: '#F3CF4B', blue: '#5E93BE' };
const grid = (w, h) => {
  const a = Array.from({ length: h }, () => Array(w).fill(null));
  const set = (x, y, c) => { if (x >= 0 && y >= 0 && x < w && y < h) a[y][x] = c && K[c]; };
  const rect = (x, y, rw, rh, c) => { for (let j = 0; j < rh; j++) for (let i = 0; i < rw; i++) set(x + i, y + j, c); };
  const stamp = (x, y, rows, c) => rows.forEach((r, j) => [...r].forEach((ch, i) => { if (ch === '#') set(x + i, y + j, c); }));
  return { a, w, h, set, rect, stamp };
};
// Cardboard: a lit rim on top, the near side in the light, the right side turning away, wear along the bottom.
const carton = (w, h) => {
  const g = grid(w, h);
  g.rect(0, 0, w, h, 'line');
  g.rect(1, 1, w - 2, h - 2, 'base');
  g.rect(1, 1, w - 2, 1, 'rim');
  g.rect(1, 2, w - 2, 1, 'lit');
  g.rect(1, 2, 1, h - 3, 'lit');
  g.rect(w - 4, 3, 3, h - 4, 'shade');
  for (let y = 3; y < h - 1; y++) if ((y & 1) === 0) g.set(w - 5, y, 'shade');
  for (let x = 2; x < w - 1; x++) { g.set(x, h - 2, 'shade'); if (x & 1) g.set(x, h - 3, 'shade'); }
  for (let x = 4; x < w - 6; x += 5) g.set(x, h - 5, 'lit');
  return g;
};
const tape = (g, x, w, len) => { g.rect(x, 1, w, len, 'tape'); g.rect(x + w - 1, 1, 1, len, 'tape2'); for (let i = 0; i < w; i += 2) g.set(x + i, len + 1, 'tape2'); };
const done = (name, g) => emit(name, g.w, g.h, (x, y) => g.a[y][x]);
{ // a paw stamp
  const g = carton(24, 20); tape(g, 9, 5, 5);
  g.stamp(6, 9, ['..#.#..', '#.#.#.#', '#.....#', '..###..', '.#####.', '.##.##.'], 'red'); done('boxPaw', g);
}
{ // this side up
  const g = carton(24, 17); g.rect(1, 4, 22, 3, 'tape'); g.rect(1, 6, 22, 1, 'tape2'); g.rect(20, 4, 3, 2, 'tape2');
  for (const x of [5, 12]) g.stamp(x, 8, ['..#..', '.###.', '#####', '..#..', '..#..'], 'ink'); g.rect(5, 14, 12, 1, 'ink'); done('boxUp', g);
}
{ // an address label and a hand hole
  const g = carton(24, 22); g.rect(8, 1, 7, 3, 'tape'); g.rect(8, 4, 7, 1, 'tape2');
  g.rect(7, 6, 9, 2, 'dark'); g.rect(7, 8, 9, 1, 'rim');
  g.rect(4, 11, 13, 8, 'paper'); g.rect(4, 18, 13, 1, 'tape2'); g.rect(5, 12, 4, 1, 'red'); g.rect(5, 14, 6, 1, 'ink'); g.rect(5, 16, 5, 1, 'ink');
  g.rect(12, 12, 4, 5, 'blue'); g.rect(13, 13, 2, 2, 'eye'); done('boxPost', g);
}
{ // somebody is in
  const g = carton(24, 20); tape(g, 9, 5, 2);
  for (let y = -5; y <= 5; y++) for (let x = -6; x <= 6; x++) { const d = Math.hypot(x / 6.3, y / 5.3); if (d < 1) g.set(11 + x, 11 + y, d > 0.82 ? 'deep' : 'dark'); }
  for (const x of [7, 12]) { g.rect(x, 10, 3, 3, 'eye'); g.rect(x + 1, 10, 1, 3, 'dark'); } done('boxEyes', g);
}
{ // a small one tied with string
  const g = carton(22, 12); g.rect(1, 5, 20, 1, 'red'); g.rect(9, 1, 1, 10, 'red'); g.set(9, 5, 'red2');
  g.stamp(6, 2, ['##.##', '#.#.#', '.#.#.'], 'red'); g.rect(14, 7, 5, 3, 'paper'); g.rect(15, 8, 3, 1, 'ink'); done('boxTied', g);
}
{ // flaps folded out round a dark opening; stands on a parcel of 24
  const g = grid(32, 6);
  g.rect(4, 4, 24, 2, 'dark'); g.rect(4, 3, 24, 1, 'deep');
  for (let i = 0; i < 6; i++) { g.rect(i, Math.max(0, 4 - i), 1, 2, 'lit'); g.set(i, Math.max(0, 4 - i), 'rim'); g.set(i, Math.max(0, 4 - i) + 2, 'line'); g.rect(31 - i, Math.max(0, 4 - i), 1, 2, 'base'); g.set(31 - i, Math.max(0, 4 - i), 'lit'); g.set(31 - i, Math.max(0, 4 - i) + 2, 'line'); }
  g.rect(4, 5, 24, 1, 'rim'); done('flaps', g);
}
const src = fs.readFileSync(cart, 'utf8'), head = '// <sprites: scripts/box-hop-sprites.js>\n', tail = '// </sprites>\n';
const a = src.indexOf(head), b = src.indexOf(tail);
if (a < 0 || b < a) throw new Error('marker lines missing in ' + cart);
fs.writeFileSync(cart, src.slice(0, a + head.length) + out.join('\n') + '\n' + src.slice(b));
console.log(Object.entries(places).map(([n, p]) => `${n} ${p}`).join('\n'), '\n' + out.filter((l) => l.startsWith('sprite')).length + ' sprites');
