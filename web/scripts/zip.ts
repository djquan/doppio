import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { crc32, deflateRawSync } from 'node:zlib';

/** 1980-01-01, so that the same files always make the same archive. */
const DATE = 0x0021;

/** A zip archive of a folder, with everything inside one folder called `name`. */
export function zipOf(folder: string, name: string): Buffer {
  const files = readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((f) => f.isFile())
    .map((f) => join(f.parentPath, f.name))
    .sort();
  const parts: Buffer[] = [];
  const directory: Buffer[] = [];
  let at = 0;
  for (const file of files) {
    const path = Buffer.from(`${name}/${relative(folder, file).split(sep).join('/')}`);
    const data = readFileSync(file);
    const packed = deflateRawSync(data);
    // Version 2.0, UTF-8 names, deflate, date, checksum, sizes, length of the name.
    const about = Buffer.alloc(26);
    [20, 0x0800, 8, 0, DATE].forEach((v, i) => about.writeUInt16LE(v, i * 2));
    [crc32(data), packed.length, data.length].forEach((v, i) => about.writeUInt32LE(v, 10 + i * 4));
    about.writeUInt16LE(path.length, 22);
    parts.push(Buffer.from('PK\x03\x04'), about, path, packed);
    const where = Buffer.alloc(14);
    where.writeUInt32LE(at, 10);
    directory.push(Buffer.from('PK\x01\x02'), Buffer.from([20, 0]), about, where, path);
    at += 4 + about.length + path.length + packed.length;
  }
  const index = Buffer.concat(directory);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(files.length, 4);
  end.writeUInt16LE(files.length, 6);
  end.writeUInt32LE(index.length, 8);
  end.writeUInt32LE(at, 12);
  return Buffer.concat([...parts, index, Buffer.from('PK\x05\x06'), end]);
}
