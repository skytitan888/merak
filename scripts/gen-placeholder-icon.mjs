// SPDX-License-Identifier: MIT

// 生成 Merak M0 占位图标源图（1024x1024 PNG），零外部依赖（仅 node:zlib/node:fs）。
// M1 品牌设计定稿后用真实 1024 源图替换，再跑 `pnpm tauri icon` 重新生成全套。
// 设计：indigo-600 底（#4f46e5，与 --color-accent-bg 同源）+ 居中白色圆环（抽象"工作台/聚焦"标记）。
import { deflateSync, crc32 } from 'node:zlib';
import { writeFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const SIZE = 1024;
const BG = [0x4f, 0x46, 0xe5]; // indigo-600
const FG = [0xff, 0xff, 0xff];

// 距中心半径判定：外圆 r=300 描边宽 72（r 在 264..300 之间为白），形成圆环。
function pixel(x, y) {
  const dx = x - SIZE / 2;
  const dy = y - SIZE / 2;
  const r = Math.sqrt(dx * dx + dy * dy);
  if (r <= 300 && r >= 228) return FG;
  return BG;
}

const raw = Buffer.alloc(SIZE * (1 + SIZE * 4));
let o = 0;
for (let y = 0; y < SIZE; y++) {
  raw[o++] = 0; // filter: none
  for (let x = 0; x < SIZE; x++) {
    const [r, g, b] = pixel(x, y);
    raw[o++] = r;
    raw[o++] = g;
    raw[o++] = b;
    raw[o++] = 255;
  }
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const typeBuf = Buffer.from(type, 'ascii');
  const body = Buffer.concat([typeBuf, data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body) >>> 0);
  return Buffer.concat([len, body, crc]);
}

const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(SIZE, 0);
ihdr.writeUInt32BE(SIZE, 4);
ihdr[8] = 8; // bit depth
ihdr[9] = 6; // color type RGBA
const png = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk('IHDR', ihdr),
  chunk('IDAT', deflateSync(raw, { level: 9 })),
  chunk('IEND', Buffer.alloc(0)),
]);

const outDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri', 'icons');
mkdirSync(outDir, { recursive: true });
const out = join(outDir, 'app-icon-source.png');
writeFileSync(out, png);
console.log(`placeholder source written: ${out} (${png.length} bytes)`);
