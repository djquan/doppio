import { describe, expect, it } from 'vitest';
import { FILE_BYTES, fileProblem, fileSize } from './files.ts';

/** A file that says it is this large, because making one takes long. */
const sized = (size: number) => Object.defineProperty(new Blob(['%PDF-1.7']), 'size', { value: size });

describe('fileProblem', () => {
  it('goes by what is in the file and not by its name', async () => {
    expect(await fileProblem(new File(['%PDF-1.7 ...'], 'paper.txt'))).toBe('');
    expect(await fileProblem(new File(['PK\x03\x04mimetype'], 'book'))).toBe('');
    expect(await fileProblem(new File(['hello'], 'paper.pdf'))).toContain('This is neither');
    expect(await fileProblem(new File([], 'empty.pdf'))).toContain('This is neither');
  });
  it('takes a PDF with something in front of it, as the server does', async () => {
    expect(await fileProblem(new Blob(['x'.repeat(1019), '%PDF-']))).toBe('');
    expect(await fileProblem(new Blob(['x'.repeat(1020), '%PDF-']))).not.toBe('');
  });
  it('stops at the size where the server does', async () => {
    expect(await fileProblem(sized(FILE_BYTES))).toBe('');
    expect(await fileProblem(sized(FILE_BYTES + 1))).toContain('100 MB');
  });
});

it('says a size in the unit a person would use', () => {
  expect([1, 900, 200_000, 1_600_000, 48_000_000].map(fileSize)).toEqual(['1 KB', '1 KB', '195 KB', '1.5 MB', '46 MB']);
});
