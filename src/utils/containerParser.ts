import type { ByteSource } from '../services/local/localByteSource';
import { cleanSubtitleText } from './subtitleParser';
import type { SubtitleCue } from './subtitleParser';

export type ContainerType = 'mp4' | 'mkv' | 'ts' | 'hls' | 'unknown';

export async function probeContainer(source: ByteSource): Promise<ContainerType> {
  try {
    const bytes = await source.read(0, Math.min(256, (await source.getSize().catch(() => 256)) - 1));
    if (bytes.length < 4) return 'unknown';

    // HLS check: begins with "#EXTM3U" (accounting for optional UTF-8 BOM or whitespace)
    const text = new TextDecoder('utf-8').decode(bytes.subarray(0, Math.min(bytes.length, 32)));
    if (text.trim().startsWith('#EXTM3U') || text.includes('#EXT-X-')) {
      return 'hls';
    }

    // MKV / EBML check: begins with 1A 45 DF A3
    if (bytes[0] === 0x1A && bytes[1] === 0x45 && bytes[2] === 0xDF && bytes[3] === 0xA3) {
      return 'mkv';
    }

    // MP4 check: standard box at byte 4-7 (ftyp, moov, mdat, free, wide)
    if (bytes.length >= 8) {
      const type = new TextDecoder('utf-8').decode(bytes.subarray(4, 8)).toLowerCase();
      if (['ftyp', 'moov', 'mdat', 'free', 'wide', 'styp'].includes(type)) {
        return 'mp4';
      }
    }

    // MPEG-TS check: 0x47 sync byte at index 0 and 188
    if (bytes[0] === 0x47) {
      if (bytes.length < 189 || bytes[188] === 0x47) {
        return 'ts';
      }
    }
  } catch (e) {
    console.error('Failed to probe magic bytes:', e);
  }
  return 'unknown';
}

class DataViewReader {
  public view: DataView;
  public offset = 0;

  constructor(buffer: Uint8Array) {
    this.view = new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength);
  }

  readUint32(): number {
    const val = this.view.getUint32(this.offset, false);
    this.offset += 4;
    return val;
  }

  readUint64(): number {
    const high = this.view.getUint32(this.offset, false);
    const low = this.view.getUint32(this.offset + 4, false);
    this.offset += 8;
    return high * 0x100000000 + low;
  }

  readString(len: number): string {
    const bytes = new Uint8Array(this.view.buffer, this.view.byteOffset + this.offset, len);
    this.offset += len;
    return new TextDecoder('utf-8').decode(bytes);
  }

  skip(bytes: number) {
    this.offset += bytes;
  }

  hasMore(len = 1): boolean {
    return this.offset + len <= this.view.byteLength;
  }
}

export interface TrackOffsetMap {
  timeToOffset: { time: number; offset: number }[];
  duration: number;
  timescale: number;
}

export interface MP4TrackInfo {
  id: number;
  type: 'video' | 'audio' | 'subtitle';
  codec: string;
  language?: string;
  seekMap?: TrackOffsetMap;
}

export async function parseMp4(source: ByteSource): Promise<{ duration: number; tracks: MP4TrackInfo[] }> {
  const size = await source.getSize();
  let offset = 0;
  let tracks: MP4TrackInfo[] = [];
  let duration = 0;

  while (offset < size) {
    const headerBytes = await source.read(offset, Math.min(offset + 7, size - 1));
    if (headerBytes.length < 8) break;

    const reader = new DataViewReader(headerBytes);
    let boxSize = reader.readUint32();
    const boxType = reader.readString(4);
    let headerSize = 8;

    if (boxSize === 1) {
      const sizeBytes = await source.read(offset + 8, Math.min(offset + 15, size - 1));
      const sizeReader = new DataViewReader(sizeBytes);
      boxSize = sizeReader.readUint64();
      headerSize = 16;
    }

    if (boxType === 'moov') {
      const moovData = await source.read(offset + headerSize, offset + boxSize - 1);
      const moovResult = parseMoov(moovData);
      duration = moovResult.duration;
      tracks = moovResult.tracks;
      break;
    }

    if (boxSize === 0) {
      // Box extends to EOF (typical of non-faststart mdat)
      break;
    }

    if (boxSize <= 0) break;
    offset += boxSize;
  }

  // Non-faststart MP4 fallback: If moov was not found near the beginning, search the tail of the file
  if (tracks.length === 0 && size > 16) {
    try {
      const tailLen = Math.min(size, 4 * 1024 * 1024);
      const tailStart = size - tailLen;
      const tailBytes = await source.read(tailStart, size - 1);
      for (let i = 0; i <= tailBytes.length - 8; i++) {
        if (tailBytes[i + 4] === 0x6d && tailBytes[i + 5] === 0x6f && tailBytes[i + 6] === 0x6f && tailBytes[i + 7] === 0x76) {
          const view = new DataView(tailBytes.buffer, tailBytes.byteOffset + i, 8);
          let boxSize = view.getUint32(0, false);
          let headerSize = 8;
          if (boxSize === 1 && i + 16 <= tailBytes.length) {
            const high = view.getUint32(8, false);
            const low = view.getUint32(12, false);
            boxSize = high * 0x100000000 + low;
            headerSize = 16;
          }
          if (boxSize > headerSize) {
            const moovPayloadStart = tailStart + i + headerSize;
            const moovPayloadEnd = Math.min(size - 1, tailStart + i + boxSize - 1);
            const moovData = await source.read(moovPayloadStart, moovPayloadEnd);
            const moovResult = parseMoov(moovData);
            if (moovResult.tracks.length > 0) {
              duration = moovResult.duration;
              tracks = moovResult.tracks;
              break;
            }
          }
        }
      }
    } catch (e) {
      console.warn('[parseMp4] Fallback tail probe for moov atom failed:', e);
    }
  }

  return { duration, tracks };
}

function parseMoov(data: Uint8Array): { duration: number; tracks: MP4TrackInfo[] } {
  let duration = 0;
  let movieTimescale = 1000;
  const tracks: MP4TrackInfo[] = [];
  
  const rootReader = new DataViewReader(data);
  
  function traverseBoxes(reader: DataViewReader, callback: (type: string, boxData: Uint8Array) => void) {
    while (reader.hasMore(8)) {
      const boxSize = reader.readUint32();
      const boxType = reader.readString(4);
      let payloadSize = boxSize - 8;
      
      if (boxSize === 1) {
        const size64 = reader.readUint64();
        payloadSize = size64 - 16;
      }
      
      if (payloadSize < 0) break;
      
      const payload = new Uint8Array(reader.view.buffer, reader.view.byteOffset + reader.offset, Math.min(payloadSize, reader.view.byteLength - reader.offset));
      
      callback(boxType, payload);
      reader.skip(Math.min(payloadSize, reader.view.byteLength - reader.offset));
    }
  }

  traverseBoxes(rootReader, (type, payload) => {
    if (type === 'mvhd') {
      const r = new DataViewReader(payload);
      const version = r.readUint32() >> 24;
      if (version === 1) {
        r.skip(16);
        movieTimescale = r.readUint32();
        duration = r.readUint64() / movieTimescale;
      } else {
        r.skip(8);
        movieTimescale = r.readUint32();
        duration = r.readUint32() / movieTimescale;
      }
    } else if (type === 'trak') {
      const track = parseTrak(payload);
      if (track) {
        tracks.push(track);
      }
    }
  });

  return { duration, tracks };
}

function parseTrak(data: Uint8Array): MP4TrackInfo | null {
  const reader = new DataViewReader(data);
  let id = 0;
  let type: 'video' | 'audio' | 'subtitle' | null = null;
  let codec = 'Unknown';
  let language = 'und';
  let timescale = 1000;
  
  const stco: number[] = [];
  let stsz: number[] = [];
  const stts: { count: number; delta: number }[] = [];
  const stsc: { firstChunk: number; samplesPerChunk: number; sampleDescIndex: number }[] = [];

  function traverse(r: DataViewReader) {
    while (r.hasMore(8)) {
      const boxSize = r.readUint32();
      const boxType = r.readString(4);
      const payloadSize = boxSize - 8;
      
      if (boxType === 'tkhd') {
        const tr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        const version = tr.readUint32() >> 24;
        if (version === 1) {
          tr.skip(16);
          id = tr.readUint32();
        } else {
          tr.skip(8);
          id = tr.readUint32();
        }
      } else if (boxType === 'mdia' || boxType === 'minf' || boxType === 'stbl') {
        const subReader = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        traverse(subReader);
      } else if (boxType === 'mdhd') {
        const mr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        const version = mr.readUint32() >> 24;
        if (version === 1) {
          mr.skip(16);
          timescale = mr.readUint32();
        } else {
          mr.skip(8);
          timescale = mr.readUint32();
        }
        mr.skip(version === 1 ? 8 : 4); // duration precedes packed ISO 639-2 language
        const langCode = mr.readUint32() >>> 16;
        const char1 = String.fromCharCode(((langCode >> 10) & 0x1F) + 0x60);
        const char2 = String.fromCharCode(((langCode >> 5) & 0x1F) + 0x60);
        const char3 = String.fromCharCode((langCode & 0x1F) + 0x60);
        language = /^[a-z]{3}$/.test(char1 + char2 + char3) ? char1 + char2 + char3 : 'und';
      } else if (boxType === 'hdlr') {
        const hr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        hr.skip(8);
        const handlerType = hr.readString(4);
        if (handlerType === 'vide') type = 'video';
        else if (handlerType === 'soun') type = 'audio';
        else if (handlerType === 'sbtl' || handlerType === 'subt' || handlerType === 'text') type = 'subtitle';
      } else if (boxType === 'stsd') {
        const sr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        sr.skip(8);
        if (sr.hasMore(8)) {
          sr.skip(4);
          codec = sr.readString(4);
        }
      } else if (boxType === 'stco') {
        const cr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        cr.skip(4);
        const count = cr.readUint32();
        for (let i = 0; i < count; i++) {
          if (cr.hasMore(4)) stco.push(cr.readUint32());
        }
      } else if (boxType === 'co64') {
        const cr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        cr.skip(4);
        const count = cr.readUint32();
        for (let i = 0; i < count; i++) {
          if (cr.hasMore(8)) stco.push(cr.readUint64());
        }
      } else if (boxType === 'stsz') {
        const sr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        sr.skip(4);
        const sampleSize = sr.readUint32();
        const count = sr.readUint32();
        if (sampleSize > 0) {
          stsz = new Array(count).fill(sampleSize);
        } else {
          for (let i = 0; i < count; i++) {
            if (sr.hasMore(4)) stsz.push(sr.readUint32());
          }
        }
      } else if (boxType === 'stts') {
        const tr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        tr.skip(4);
        const count = tr.readUint32();
        for (let i = 0; i < count; i++) {
          if (tr.hasMore(8)) {
            stts.push({
              count: tr.readUint32(),
              delta: tr.readUint32()
            });
          }
        }
      } else if (boxType === 'stsc') {
        const sr = new DataViewReader(new Uint8Array(r.view.buffer, r.view.byteOffset + r.offset, payloadSize));
        sr.skip(4);
        const count = sr.readUint32();
        for (let i = 0; i < count; i++) {
          if (sr.hasMore(12)) {
            stsc.push({
              firstChunk: sr.readUint32(),
              samplesPerChunk: sr.readUint32(),
              sampleDescIndex: sr.readUint32()
            });
          }
        }
      }
      
      r.skip(payloadSize);
    }
  }

  traverse(reader);
  if (!type) return null;

  const seekMap = buildMp4SeekMap(stco, stsz, stts, stsc, timescale);

  return {
    id,
    type,
    codec,
    language,
    seekMap
  };
}

function buildMp4SeekMap(
  stco: number[],
  stsz: number[],
  stts: { count: number; delta: number }[],
  stsc: { firstChunk: number; samplesPerChunk: number; sampleDescIndex: number }[],
  timescale: number
): TrackOffsetMap {
  const timeToOffset: { time: number; offset: number }[] = [];
  
  if (stco.length === 0 || stsz.length === 0 || stsc.length === 0) {
    return { timeToOffset: [], duration: 0, timescale };
  }

  let sampleIndex = 0;
  let time = 0;
  
  const getSamplesPerChunk = (chunkIdx: number): number => {
    let samples = 0;
    for (let i = 0; i < stsc.length; i++) {
      if (chunkIdx >= stsc[i].firstChunk) {
        samples = stsc[i].samplesPerChunk;
      } else {
        break;
      }
    }
    return samples;
  };

  let sttsEntryIdx = 0;
  let sttsSamplesLeft = stts.length > 0 ? stts[0].count : 0;
  let currentDelta = stts.length > 0 ? stts[0].delta : 0;

  const getSampleDelta = () => {
    if (sttsSamplesLeft === 0) {
      sttsEntryIdx++;
      if (sttsEntryIdx < stts.length) {
        sttsSamplesLeft = stts[sttsEntryIdx].count;
        currentDelta = stts[sttsEntryIdx].delta;
      } else {
        currentDelta = 0;
      }
    }
    if (sttsSamplesLeft > 0) sttsSamplesLeft--;
    return currentDelta;
  };

  for (let c = 0; c < stco.length; c++) {
    const chunkOffset = stco[c];
    const samplesInChunk = getSamplesPerChunk(c + 1);
    
    let currentSampleOffset = chunkOffset;
    
    for (let s = 0; s < samplesInChunk; s++) {
      if (sampleIndex >= stsz.length) break;
      
      const sampleSize = stsz[sampleIndex];
      const delta = getSampleDelta();
      
      timeToOffset.push({
        time: time / timescale,
        offset: currentSampleOffset
      });
      
      currentSampleOffset += sampleSize;
      time += delta;
      sampleIndex++;
    }
  }

  const filtered: { time: number; offset: number }[] = [];
  let lastTime = -999;
  for (const pt of timeToOffset) {
    if (pt.time - lastTime >= 2.0) {
      filtered.push(pt);
      lastTime = pt.time;
    }
  }

  return {
    timeToOffset: filtered,
    duration: time / timescale,
    timescale
  };
}

export class EbmlReader {
  public data: Uint8Array;
  public offset = 0;

  constructor(data: Uint8Array) {
    this.data = data;
  }

  hasMore(len = 1): boolean {
    return this.offset + len <= this.data.length;
  }

  readVint(): { value: number; length: number } {
    const firstByte = this.data[this.offset];
    let mask = 0x80;
    let length = 1;
    
    while (mask > 0 && (firstByte & mask) === 0) {
      mask >>= 1;
      length++;
    }
    
    if (length > 8 || this.offset + length > this.data.length) {
      throw new Error(`Invalid VINT length: ${length}`);
    }

    let value = firstByte & (mask - 1);
    for (let i = 1; i < length; i++) {
      value = (value * 256) + this.data[this.offset + i];
    }
    
    this.offset += length;

    // Check if it is unknown size (all bits 1s)
    const maxVal = Math.pow(2, 7 * length) - 1;
    if (value === maxVal) {
      return { value: -1, length };
    }

    return { value, length };
  }

  readId(): number {
    const start = this.offset;
    const { length } = this.readVint();
    
    let id = 0;
    for (let i = 0; i < length; i++) {
      id = (id * 256) + this.data[start + i];
    }
    return id;
  }

  readUint(size: number): number {
    let value = 0;
    for (let i = 0; i < size; i++) {
      value = (value * 256) + this.data[this.offset + i];
    }
    this.offset += size;
    return value;
  }

  readFloat(size: number): number {
    const buf = new Uint8Array(this.data.buffer, this.data.byteOffset + this.offset, size);
    this.offset += size;
    const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
    if (size === 4) return view.getFloat32(0, false);
    if (size === 8) return view.getFloat64(0, false);
    return 0;
  }

  readString(size: number): string {
    const bytes = this.data.subarray(this.offset, this.offset + size);
    this.offset += size;
    return new TextDecoder('utf-8').decode(bytes);
  }

  skip(size: number) {
    this.offset += size;
  }
}

export function normalizeMkvCodec(codecId: string): string {
  if (!codecId) return '';
  const c = codecId.toUpperCase();
  if (c.includes('EAC3') || c.includes('EC3') || c.includes('DDP')) return 'eac3';
  if (c.includes('AC3')) return 'ac3';
  if (c.includes('AAC')) return 'aac';
  if (c.includes('OPUS')) return 'opus';
  if (c.includes('VORBIS')) return 'vorbis';
  if (c.includes('DTS')) return 'dts';
  if (c.includes('TRUEHD') || c.includes('MLP')) return 'truehd';
  if (c.includes('FLAC')) return 'flac';
  if (c.includes('MP3') || c.includes('MPEG/L3')) return 'mp3';
  if (c.includes('HEVC') || c.includes('H265')) return 'hevc';
  if (c.includes('AVC') || c.includes('H264')) return 'h264';
  if (c.includes('VP9')) return 'vp9';
  if (c.includes('AV1')) return 'av1';
  if (c.includes('UTF8') || c.includes('SRT')) return 'subrip';
  if (c.includes('ASS')) return 'ass';
  if (c.includes('SSA')) return 'ssa';
  return codecId.toLowerCase();
}

export interface MKVTrackInfo {
  number: number;
  type: 'video' | 'audio' | 'subtitle';
  codec: string;
  language?: string;
  title?: string;
}

export async function parseMkv(source: ByteSource): Promise<{ duration: number; tracks: MKVTrackInfo[]; seekMap: { time: number; offset: number }[]; timecodeScale: number; firstClusterOffset: number }> {
  const size = await source.getSize();
  let offset = 0;
  let duration = 0;
  let timecodeScale = 1000000;
  let firstClusterOffset = 0;
  const tracks: MKVTrackInfo[] = [];
  const seekMap: { time: number; offset: number }[] = [];
  
  let segmentOffset = 0;
  let cuesOffset = 0;

  while (offset < size) {
    const headerBytes = await source.read(offset, Math.min(offset + 15, size - 1));
    if (headerBytes.length < 2) break;

    const r = new EbmlReader(headerBytes);
    let id: number;
    let elementSize: number;
    
    try {
      id = r.readId();
      const vintSize = r.readVint();
      elementSize = vintSize.value;
    } catch (e) {
      break;
    }
    
    const headerSize = r.offset;

    // If we hit a Cluster (media body), record firstClusterOffset
    if (id === 0x1F43B675) { // Cluster
      if (firstClusterOffset === 0) {
        firstClusterOffset = offset;
      }
      if (tracks.length > 0 && duration > 0) {
        break;
      }
    }

    if (id === 0x18538067) { // Segment
      segmentOffset = offset + headerSize;
      offset += headerSize;
      continue;
    }

    if (id === 0x114D9B74) { // SeekHead
      const seekHeadBytes = await source.read(offset + headerSize, offset + headerSize + elementSize - 1);
      const sr = new EbmlReader(seekHeadBytes);
      while (sr.hasMore(2)) {
        const subId = sr.readId();
        const subSize = sr.readVint().value;
        if (subId === 0x4DBB) {
          let seekId = 0;
          let seekPos = 0;
          const entryReader = new EbmlReader(seekHeadBytes.subarray(sr.offset, sr.offset + subSize));
          while (entryReader.hasMore(2)) {
            const entryId = entryReader.readId();
            const entrySize = entryReader.readVint().value;
            if (entryId === 0x53AB) {
              const idBytes = entryReader.data.subarray(entryReader.offset, entryReader.offset + entrySize);
              entryReader.skip(entrySize);
              for (const b of idBytes) {
                seekId = (seekId * 256) + b;
              }
            } else if (entryId === 0x53AC) {
              seekPos = entryReader.readUint(entrySize);
            } else {
              entryReader.skip(entrySize);
            }
          }
          if (seekId === 0x1C53BB6B) {
            cuesOffset = segmentOffset + seekPos;
          }
          sr.skip(subSize);
        } else {
          sr.skip(subSize);
        }
      }
    } else if (id === 0x1549A966) { // Info
      const infoBytes = await source.read(offset + headerSize, offset + headerSize + elementSize - 1);
      const ir = new EbmlReader(infoBytes);
      let rawDuration = 0;
      while (ir.hasMore(2)) {
        const subId = ir.readId();
        const subSize = ir.readVint().value;
        if (subId === 0x2AD7B1) {
          timecodeScale = ir.readUint(subSize);
        } else if (subId === 0x4489) {
          rawDuration = ir.readFloat(subSize);
        } else {
          ir.skip(subSize);
        }
      }
      duration = (rawDuration * timecodeScale) / 1000000000;
    } else if (id === 0x1654AE6B) { // Tracks
      const tracksBytes = await source.read(offset + headerSize, offset + headerSize + elementSize - 1);
      const tr = new EbmlReader(tracksBytes);
      while (tr.hasMore(2)) {
        const subId = tr.readId();
        const subSize = tr.readVint().value;
        if (subId === 0xAE) {
          const entryReader = new EbmlReader(tracksBytes.subarray(tr.offset, tr.offset + subSize));
          let num = 0;
          let trackTypeVal = 0;
          let codecId = '';
          let lang = 'und';
          let trackTitle: string | undefined = undefined;
          while (entryReader.hasMore(2)) {
            const entryId = entryReader.readId();
            const entrySize = entryReader.readVint().value;
            if (entryId === 0xD7) {
              num = entryReader.readUint(entrySize);
            } else if (entryId === 0x83) {
              trackTypeVal = entryReader.readUint(entrySize);
            } else if (entryId === 0x86) {
              codecId = entryReader.readString(entrySize);
            } else if (entryId === 0x22B59C || entryId === 0x22B59D) {
              lang = entryReader.readString(entrySize);
            } else if (entryId === 0x536E) {
              trackTitle = entryReader.readString(entrySize);
            } else {
              entryReader.skip(entrySize);
            }
          }
          let type: 'video' | 'audio' | 'subtitle' | null = null;
          if (trackTypeVal === 1) type = 'video';
          else if (trackTypeVal === 2) type = 'audio';
          else if (trackTypeVal === 17) type = 'subtitle';
          
          if (type) {
            tracks.push({ number: num, type, codec: codecId, language: lang, title: trackTitle });
          }
          tr.skip(subSize);
        } else {
          tr.skip(subSize);
        }
      }
    }

    if (elementSize < 0) {
      offset += headerSize;
    } else {
      offset += headerSize + elementSize;
    }
  }

  // If cuesOffset wasn't found in SeekHead, probe the tail of the MKV file for Cues (0x1C53BB6B)
  if (cuesOffset === 0 && size > 16) {
    try {
      const tailLen = Math.min(size, 2 * 1024 * 1024);
      const tailStart = size - tailLen;
      const tailBytes = await source.read(tailStart, size - 1);
      for (let i = 0; i <= tailBytes.length - 4; i++) {
        if (tailBytes[i] === 0x1C && tailBytes[i + 1] === 0x53 && tailBytes[i + 2] === 0xBB && tailBytes[i + 3] === 0x6B) {
          cuesOffset = tailStart + i;
          break;
        }
      }
    } catch (tailErr) {
      console.warn('[parseMkv] Tail probe for Cues failed:', tailErr);
    }
  }

  if (cuesOffset > 0) {
    try {
      const cuesHeaderBytes = await source.read(cuesOffset, cuesOffset + 11);
      const cr = new EbmlReader(cuesHeaderBytes);
      cr.readId();
      const cuesSize = cr.readVint().value;
      const cuesHeaderSize = cr.offset;

      const cuesBytes = await source.read(cuesOffset + cuesHeaderSize, cuesOffset + cuesHeaderSize + cuesSize - 1);
      const cuesReader = new EbmlReader(cuesBytes);
      while (cuesReader.hasMore(2)) {
        const subId = cuesReader.readId();
        const subSize = cuesReader.readVint().value;
        if (subId === 0xBB) {
          const cpReader = new EbmlReader(cuesBytes.subarray(cuesReader.offset, cuesReader.offset + subSize));
          let timecode = 0;
          let clusterPos = 0;
          while (cpReader.hasMore(2)) {
            const cpId = cpReader.readId();
            const cpSize = cpReader.readVint().value;
            if (cpId === 0xB3) {
              timecode = cpReader.readUint(cpSize);
            } else if (cpId === 0xB7) {
              const posReader = new EbmlReader(cuesBytes.subarray(cuesReader.offset + cpReader.offset, cuesReader.offset + cpReader.offset + cpSize));
              while (posReader.hasMore(2)) {
                const posId = posReader.readId();
                const posSize = posReader.readVint().value;
                if (posId === 0xF1) {
                  clusterPos = posReader.readUint(posSize);
                } else {
                  posReader.skip(posSize);
                }
              }
              cpReader.skip(cpSize);
            } else {
              cpReader.skip(cpSize);
            }
          }
          seekMap.push({
            time: (timecode * timecodeScale) / 1000000000,
            offset: segmentOffset + clusterPos
          });
          cuesReader.skip(subSize);
        } else {
          cuesReader.skip(subSize);
        }
      }
    } catch (e) {
      console.error('Failed to parse Matroska Cues:', e);
    }
  }

  return { duration, tracks, seekMap, timecodeScale, firstClusterOffset };
}

// Helper to read ID and VINT size from a ByteSource
async function readIdAndSize(
  source: ByteSource,
  offset: number,
  signal?: AbortSignal
): Promise<{ id: number; size: number; headerSize: number; vintLength: number; buffer?: Uint8Array }> {
  // Read up to 12 bytes
  const bytes = await source.read(offset, offset + 11, signal);
  if (bytes.length === 0) {
    throw new Error('EOF');
  }
  const r = new EbmlReader(bytes);
  const id = r.readId();
  const vint = r.readVint();
  return {
    id,
    size: vint.value,
    headerSize: r.offset,
    vintLength: vint.length,
    buffer: bytes
  };
}

function processSubtitleText(text: string, isAss?: boolean): string {
  if (isAss) {
    let commaCount = 0;
    let pos = 0;
    while (commaCount < 8 && pos < text.length) {
      if (text[pos] === ',') {
        commaCount++;
      }
      pos++;
    }
    if (commaCount === 8) {
      return text.substring(pos);
    }
  } else if (/^\d+,\d+,/.test(text)) {
    let commaCount = 0;
    let pos = 0;
    while (commaCount < 8 && pos < text.length) {
      if (text[pos] === ',') {
        commaCount++;
      }
      pos++;
    }
    if (commaCount === 8) {
      return text.substring(pos);
    }
  }
  return text;
}

export async function extractMkvSubtitles(
  source: ByteSource,
  targetTrackNumber: number,
  timecodeScale: number,
  seekMap: { time: number; offset: number }[],
  firstClusterOffset: number,
  time: number,
  subDuration: number,
  onCuesProgress?: (cues: SubtitleCue[]) => void,
  signal?: AbortSignal,
  isAss?: boolean
): Promise<SubtitleCue[]> {
  const cues: SubtitleCue[] = [];
  const fileSize = await source.getSize();
  
  // Find startOffset using seekMap or fallback to sequential cluster scan
  let startOffset = firstClusterOffset || 0;

  if (seekMap && seekMap.length > 0) {
    const startEntry = seekMap.reduce((prev: any, curr: any) => {
      if (curr.time <= Math.max(0, time - 10)) {
        return curr;
      }
      return prev;
    }, seekMap[0]);
    startOffset = startEntry ? startEntry.offset : (firstClusterOffset || 0);
  } else {
    // Sequential Cluster Scan Fallback
    let scanOffset = firstClusterOffset || 0;
    while (scanOffset < fileSize) {
      if (signal?.aborted) break;
      try {
        const el = await readIdAndSize(source, scanOffset, signal);
        if (el.id === 0x18538067) { // Segment
          scanOffset += el.headerSize;
          continue;
        }
        if (el.id === 0x1F43B675) { // Cluster
          // Read Timecode inside Cluster
          let clusterTimecode = 0;
          try {
            const clusterHeaderOffset = scanOffset + el.headerSize;
            const clusterBytes = await source.read(clusterHeaderOffset, Math.min(clusterHeaderOffset + 80, fileSize - 1), signal);
            const cr = new EbmlReader(clusterBytes);
            while (cr.hasMore(2)) {
              const childId = cr.readId();
              const childSize = cr.readVint().value;
              if (childId === 0xE7) {
                clusterTimecode = cr.readUint(childSize);
                break;
              } else {
                cr.skip(childSize);
              }
            }
          } catch (e: any) {
            if (signal?.aborted || e?.name === 'AbortError' || String(e?.message || e).toLowerCase().includes('abort')) {
              return cues;
            }
            console.warn('[extractMkvSubtitles] Failed to parse cluster timecode:', e);
          }
          const clusterTimeSec = (clusterTimecode * timecodeScale) / 1000000000;
          
          if (clusterTimeSec >= Math.max(0, time - 15)) {
            // Found target cluster!
            startOffset = scanOffset;
            break;
          }
          
          // Skip this cluster
          if (el.size > 0) {
            scanOffset += el.headerSize + el.size;
          } else {
            scanOffset += el.headerSize;
          }
        } else {
          // Skip non-cluster element
          if (el.size > 0) {
            scanOffset += el.headerSize + el.size;
          } else {
            scanOffset += el.headerSize;
          }
        }
      } catch (err) {
        break;
      }
    }
  }

  // Cues parsing contiguous loop
  const endOffset = fileSize;

  let currentOffset = startOffset;
  let clusterTimecode = 0;
  let iterations = 0;

  while (currentOffset < endOffset) {
    if (signal?.aborted) break;

    // Yield to the event loop every 100 iterations to avoid freezing the main thread and stalling audio/video sync
    if (++iterations % 100 === 0) {
      await new Promise(resolve => setTimeout(resolve, 0));
    }

    if (iterations > 50000) {
      console.warn('[extractMkvSubtitles] Safety iteration limit reached (50,000), stopping scan');
      break;
    }

    try {
      const sub = await readIdAndSize(source, currentOffset, signal);
      const subHeaderOffset = currentOffset + sub.headerSize;

      if (sub.id === 0x1F43B675) { // Cluster
        // Inspect Cluster's timecode directly from its first few bytes to fast-skip clusters outside window
        let cTimeSec = -1;
        try {
          const previewLen = Math.min(80, sub.size > 0 ? sub.size : 80);
          const previewBytes = await source.read(subHeaderOffset, Math.min(subHeaderOffset + previewLen - 1, fileSize - 1), signal);
          const cr = new EbmlReader(previewBytes);
          while (cr.hasMore(2)) {
            const childId = cr.readId();
            const childSize = cr.readVint().value;
            if (childId === 0xE7) {
              const cTimecode = cr.readUint(childSize);
              cTimeSec = (cTimecode * timecodeScale) / 1000000000;
              break;
            } else {
              cr.skip(childSize);
            }
          }
        } catch (e: any) {
          if (signal?.aborted || e?.name === 'AbortError') return cues;
        }

        if (cTimeSec >= 0) {
          // Stop if past the target subtitle duration window
          if (cTimeSec > time + subDuration + 2) {
            break;
          }
          // Fast skip if cluster is well before our target time window
          if (cTimeSec < time - 10 && sub.size > 0) {
            currentOffset += sub.headerSize + sub.size;
            continue;
          }
          clusterTimecode = Math.round((cTimeSec * 1000000000) / timecodeScale);
        }

        // Move inside the Cluster payload contiguously
        currentOffset += Math.max(1, sub.headerSize);
        continue;
      }

      if (sub.id === 0xE7) {
        // Timecode of Cluster
        const timecodeBytes = await source.read(subHeaderOffset, subHeaderOffset + sub.size - 1, signal);
        clusterTimecode = new EbmlReader(timecodeBytes).readUint(sub.size);
        const clusterTimeSec = (clusterTimecode * timecodeScale) / 1000000000;
        if (clusterTimeSec > time + subDuration + 2) {
          break;
        }
      } else if (sub.id === 0xA3 || sub.id === 0xA1) {
        // SimpleBlock or Block
        // Fast path: use already read bytes in sub.buffer if available to check track number without extra I/O
        let blockTrackNumber: number;
        let relativeTimecode: number;
        let trackNumVintLen: number;

        const subBuf = sub.buffer;
        const availableInBuf = subBuf ? subBuf.length - sub.headerSize : 0;

        if (subBuf && availableInBuf >= 4) {
          const br = new EbmlReader(subBuf.subarray(sub.headerSize));
          const trackNumVint = br.readVint();
          blockTrackNumber = trackNumVint.value;
          trackNumVintLen = trackNumVint.length;
          relativeTimecode = (subBuf[sub.headerSize + br.offset] << 8) | subBuf[sub.headerSize + br.offset + 1];
          relativeTimecode = (relativeTimecode << 16) >> 16;
        } else {
          const headerLen = Math.min(8, sub.size);
          const blockHeaderBytes = await source.read(subHeaderOffset, subHeaderOffset + headerLen - 1, signal);
          const br = new EbmlReader(blockHeaderBytes);
          const trackNumVint = br.readVint();
          blockTrackNumber = trackNumVint.value;
          trackNumVintLen = trackNumVint.length;
          relativeTimecode = (blockHeaderBytes[br.offset] << 8) | blockHeaderBytes[br.offset + 1];
          relativeTimecode = (relativeTimecode << 16) >> 16;
        }

        if (blockTrackNumber === targetTrackNumber) {
          const payloadStart = subHeaderOffset + trackNumVintLen + 3;
          const payloadEnd = subHeaderOffset + sub.size - 1;
          
          if (payloadEnd >= payloadStart) {
            const payloadBytes = await source.read(payloadStart, payloadEnd, signal);
            const text = new TextDecoder('utf-8').decode(payloadBytes);
            
            const startTime = ((clusterTimecode + relativeTimecode) * timecodeScale) / 1000000000;
            
            cues.push({
              id: `mkv-sub-${startTime.toFixed(3)}-${Math.random().toString(36).substring(2, 5)}`,
              startTime,
              endTime: startTime + 4.0, // default duration, capped below
              text: cleanSubtitleText(processSubtitleText(text, isAss))
            });
            if (onCuesProgress && cues.length % 3 === 0) {
              onCuesProgress([...cues]);
            }
          }
        }
      } else if (sub.id === 0xA0) {
        // BlockGroup
        let bgOffset = subHeaderOffset;
        const bgEnd = subHeaderOffset + sub.size;
        let blockText = '';
        let blockStartTime = 0;
        let blockDurationVal: number | null = null;
        let gotBlock = false;

        while (bgOffset < bgEnd) {
          if (signal?.aborted) break;
          const bgSub = await readIdAndSize(source, bgOffset, signal);
          const bgSubHeaderOffset = bgOffset + bgSub.headerSize;

          if (bgSub.id === 0xA1) {
            const headerLen = Math.min(8, bgSub.size);
            const blockHeaderBytes = await source.read(bgSubHeaderOffset, bgSubHeaderOffset + headerLen - 1, signal);
            
            const br = new EbmlReader(blockHeaderBytes);
            const trackNumVint = br.readVint();
            const blockTrackNumber = trackNumVint.value;

            if (blockTrackNumber === targetTrackNumber) {
              let relativeTimecode = (blockHeaderBytes[br.offset] << 8) | blockHeaderBytes[br.offset + 1];
              relativeTimecode = (relativeTimecode << 16) >> 16;

              const payloadStart = bgSubHeaderOffset + trackNumVint.length + 3;
              const payloadEnd = bgSubHeaderOffset + bgSub.size - 1;

              if (payloadEnd >= payloadStart) {
                const payloadBytes = await source.read(payloadStart, payloadEnd, signal);
                blockText = new TextDecoder('utf-8').decode(payloadBytes);
                blockStartTime = ((clusterTimecode + relativeTimecode) * timecodeScale) / 1000000000;
                gotBlock = true;
              }
            }
          } else if (bgSub.id === 0x9B) {
            const durBytes = await source.read(bgSubHeaderOffset, bgSubHeaderOffset + bgSub.size - 1, signal);
            blockDurationVal = new EbmlReader(durBytes).readUint(bgSub.size);
          }
          bgOffset += Math.max(1, bgSub.headerSize + bgSub.size);
        }

        if (gotBlock && blockText) {
          const duration = blockDurationVal !== null ? (blockDurationVal * timecodeScale) / 1000000000 : 4.0;
          cues.push({
            id: `mkv-sub-${blockStartTime.toFixed(3)}-${Math.random().toString(36).substring(2, 5)}`,
            startTime: blockStartTime,
            endTime: blockStartTime + duration,
            text: cleanSubtitleText(processSubtitleText(blockText, isAss))
          });
          if (onCuesProgress && cues.length % 3 === 0) {
            onCuesProgress([...cues]);
          }
        }
      }

      currentOffset += Math.max(1, sub.headerSize + sub.size);
    } catch (err: any) {
      const errMsg = String(err?.message || err).toLowerCase();
      if (signal?.aborted || err?.name === 'AbortError' || errMsg.includes('abort')) {
        return cues;
      }
      console.warn('[extractMkvSubtitles] Parsing error at offset', currentOffset, err);
      // Attempt to resynchronize by searching for the next Cluster ID (0x1F43B675)
      let found = false;
      let scan = currentOffset + 1;
      const scanLimit = Math.min(scan + 10 * 1024 * 1024, fileSize - 4); // scan up to 10MB
      
      const bufferSize = 64 * 1024;
      while (scan < scanLimit) {
        if (signal?.aborted) break;
        try {
          const readEnd = Math.min(scan + bufferSize - 1, scanLimit);
          const bytes = await source.read(scan, readEnd, signal);
          if (bytes.length < 4) break;
          
          let matchIdx = -1;
          for (let i = 0; i < bytes.length - 3; i++) {
            if (bytes[i] === 0x1F && bytes[i+1] === 0x43 && bytes[i+2] === 0xB6 && bytes[i+3] === 0x75) {
              matchIdx = i;
              break;
            }
          }
          if (matchIdx !== -1) {
            currentOffset = scan + matchIdx;
            found = true;
            break;
          }
          scan += bytes.length - 3;
        } catch (scanErr: any) {
          if (signal?.aborted || scanErr?.name === 'AbortError' || (typeof scanErr?.message === 'string' && scanErr.message.toLowerCase().includes('abort'))) {
            break;
          }
          scan += bufferSize;
        }
      }
      if (!found) {
        break;
      }
    }

    if (onCuesProgress && cues.length > 0 && cues.length % 5 === 0) {
      const sortedCues = [...cues].sort((a, b) => a.startTime - b.startTime);
      if (!isAss) {
        for (let j = 0; j < sortedCues.length - 1; j++) {
          if (sortedCues[j].endTime > sortedCues[j + 1].startTime) {
            sortedCues[j].endTime = sortedCues[j + 1].startTime;
          }
        }
      }
      onCuesProgress(sortedCues);
    }
  }

  cues.sort((a, b) => a.startTime - b.startTime);
  if (!isAss) {
    for (let j = 0; j < cues.length - 1; j++) {
      if (cues[j].endTime > cues[j + 1].startTime) {
        cues[j].endTime = cues[j + 1].startTime;
      }
    }
  }

  if (onCuesProgress && cues.length > 0) {
    onCuesProgress([...cues]);
  }

  return cues;
}
