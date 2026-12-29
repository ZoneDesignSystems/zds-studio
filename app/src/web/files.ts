// The folder in memory that the engine works in. The file system comes from
// browser_wasi_shim (https://github.com/bjorn3/browser_wasi_shim), whose files
// are copied whole each time they grow. These grow by half as much again.
import { Directory, File as Plain, Inode, OpenFile, PreopenDirectory, wasi } from '@bjorn3/browser_wasi_shim';

/** Gives a file another size, with zeros in what is new. */
function resize(file: Plain, size: number) {
  const old = file.data;
  if (size <= old.buffer.byteLength - old.byteOffset) {
    file.data = new Uint8Array(old.buffer, old.byteOffset, size);
    // What was cut off before must not come back.
    if (size > old.length) file.data.fill(0, old.length);
    return;
  }
  file.data = new Uint8Array(new ArrayBuffer(Math.ceil(size * 1.5)), 0, size);
  file.data.set(old);
}

class OpenGrowing extends OpenFile {
  fd_write(data: Uint8Array) {
    const end = Number(this.file_pos) + data.length;
    if (end > this.file.data.length) resize(this.file, end);
    return super.fd_write(data);
  }
  fd_pwrite(data: Uint8Array, offset: bigint) {
    const end = Number(offset) + data.length;
    if (end > this.file.data.length) resize(this.file, end);
    return super.fd_pwrite(data, offset);
  }
  fd_filestat_set_size(size: bigint) {
    resize(this.file, Number(size));
    return wasi.ERRNO_SUCCESS;
  }
  fd_sync() {
    return wasi.ERRNO_SUCCESS;
  }
}

class Growing extends Plain {
  constructor(data: Uint8Array) {
    super(new ArrayBuffer(0));
    this.data = data;
  }
  path_open(oflags: number, rights: bigint, flags: number) {
    if (oflags & wasi.OFLAGS_TRUNC) this.data = new Uint8Array(0);
    const open = new OpenGrowing(this);
    if (flags & wasi.FDFLAGS_APPEND) open.fd_seek(0n, wasi.WHENCE_END);
    return { ret: wasi.ERRNO_SUCCESS, fd_obj: open };
  }
}

/** Makes files that grow well when the engine creates them. */
class Folder extends Directory {
  create_entry_for_path(path: string, folder: boolean) {
    const made = super.create_entry_for_path(path, folder);
    if (made.entry && !folder) {
      const parts = path.split('/').filter(Boolean);
      const name = parts.pop()!;
      const entry = new Growing(new Uint8Array(0));
      (this.find(parts) as Directory).contents.set(name, entry);
      return { ret: made.ret, entry };
    }
    return made;
  }
  find(parts: string[]): Inode | undefined {
    let at: Inode | undefined = this;
    for (const part of parts) at = at instanceof Directory ? at.contents.get(part) : undefined;
    return at;
  }
}

export class Files {
  /** For projects, for files that were chosen, for results, and for SQLite. */
  private root = new Folder(new Map(['projects', 'in', 'out', 'tmp'].map((name) => [name, new Folder(new Map())])));

  /** What the engine sees as `/`. */
  open() {
    const open = new PreopenDirectory('/', new Map());
    open.dir = this.root;
    return open;
  }

  write(path: string, data: Uint8Array) {
    const parts = path.split('/').filter(Boolean);
    const name = parts.pop()!;
    this.folder(parts).contents.set(name, new Growing(data));
  }

  /** The bytes of a file as they are now. Copy them before the engine goes on. */
  read(path: string): Uint8Array | undefined {
    const found = this.root.find(path.split('/').filter(Boolean));
    return found instanceof Plain ? found.data : undefined;
  }

  /** Makes the folder that a file will be in. */
  folderOf(path: string) {
    this.folder(path.split('/').filter(Boolean).slice(0, -1));
  }

  clear(path: string) {
    this.folder(path.split('/').filter(Boolean)).contents.clear();
  }

  /** Forgets all in a folder except the subfolders with these files. */
  keepOnly(path: string, ...files: string[]) {
    const parts = path.split('/').filter(Boolean);
    const names = files.map((f) => f.split('/').filter(Boolean)[parts.length]);
    const { contents } = this.folder(parts);
    [...contents.keys()].filter((k) => !names.includes(k)).forEach((k) => contents.delete(k));
  }

  /** Empties a folder, and gives the files that were in it. */
  take(path: string): [string, Uint8Array][] {
    const folder = this.folder(path.split('/').filter(Boolean));
    const files = [...folder.contents].filter((e): e is [string, Plain] => e[1] instanceof Plain);
    folder.contents.clear();
    return files.map(([name, file]) => [name, file.data]);
  }

  private folder(parts: string[]): Directory {
    let at: Directory = this.root;
    for (const part of parts) {
      let next = at.contents.get(part);
      if (!(next instanceof Directory)) at.contents.set(part, (next = new Folder(new Map())));
      at = next as Directory;
    }
    return at;
  }
}
