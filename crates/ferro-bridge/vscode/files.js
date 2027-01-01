'use strict';
// The files of a server for VS Code.

const { Refused } = require('./ferro');

/** How often open files are compared with the server. */
const PAUSE = 5000;

class Files {
  constructor(vscode, ferro) {
    this.vscode = vscode;
    this.ferro = ferro;
    this.changed = new vscode.EventEmitter();
    this.onDidChangeFile = this.changed.event;
    /** What VS Code wants to hear about, with the state that it knows. */
    this.watched = new Map();
    this.timer = null;
  }

  dispose() {
    clearInterval(this.timer);
    this.changed.dispose();
  }

  /** Turns an answer of Ferro into an error that VS Code knows. */
  explain(error, uri) {
    const { FileSystemError } = this.vscode;
    if (!(error instanceof Refused)) return FileSystemError.Unavailable(error.message);
    switch (error.status) {
      case 404: return FileSystemError.FileNotFound(uri);
      case 403: return FileSystemError.NoPermissions(uri);
      case 409: case 412: return FileSystemError.FileExists(uri);
      case 503: return FileSystemError.Unavailable(error.message);
      default: return new FileSystemError(error.message);
    }
  }

  async ask(method, uri, query, options) {
    try {
      return await this.ferro.ask(method, uri, query, options);
    } catch (error) {
      throw this.explain(error, uri);
    }
  }

  tell(type, ...uris) {
    this.changed.fire(uris.map((uri) => ({ type, uri })));
  }

  readType({ type, link }) {
    const { FileType } = this.vscode;
    const own = type === 'folder' ? FileType.Directory : FileType.File;
    return link ? own | FileType.SymbolicLink : own;
  }

  async stat(uri) {
    const details = JSON.parse(await this.ask('GET', uri, 'stat'));
    return {
      type: this.readType(details),
      ctime: 0,
      mtime: details.mtime,
      size: details.size,
      permissions: details.readonly ? this.vscode.FilePermission.Readonly : undefined,
    };
  }

  async readDirectory(uri) {
    const items = JSON.parse(await this.ask('GET', uri, 'list'));
    return items.map((item) => [item.name, this.readType(item)]);
  }

  async readFile(uri) {
    return new Uint8Array(await this.ask('GET', uri));
  }

  async writeFile(uri, content, { create, overwrite }) {
    const headers = {};
    if (!create) headers['If-Match'] = '*';
    else if (!overwrite) headers['If-None-Match'] = '*';
    try {
      await this.ferro.ask('PUT', uri, '', { headers, body: Buffer.from(content) });
    } catch (error) {
      const isMissing = error.status === 412 && !create;
      throw isMissing ? this.vscode.FileSystemError.FileNotFound(uri) : this.explain(error, uri);
    }
    this.tell(this.vscode.FileChangeType.Changed, uri);
  }

  async createDirectory(uri) {
    await this.ask('MKCOL', uri);
    this.tell(this.vscode.FileChangeType.Created, uri);
  }

  async delete(uri, { recursive }) {
    if (!recursive) {
      const { type } = await this.stat(uri);
      const isFolder = type === this.vscode.FileType.Directory;
      if (isFolder && (await this.readDirectory(uri)).length > 0) {
        throw new this.vscode.FileSystemError('The folder is not empty.');
      }
    }
    await this.ask('DELETE', uri);
    this.tell(this.vscode.FileChangeType.Deleted, uri);
  }

  async rename(from, to, { overwrite }) {
    if (from.authority !== to.authority) {
      throw new this.vscode.FileSystemError('Ferro moves files only on one server.');
    }
    const headers = { Overwrite: overwrite ? 'T' : 'F' };
    try {
      await this.ferro.ask('MOVE', from, '', { headers, target: to });
    } catch (error) {
      throw this.explain(error, [409, 412].includes(error.status) ? to : from);
    }
    const { Created, Deleted } = this.vscode.FileChangeType;
    this.changed.fire([{ type: Deleted, uri: from }, { type: Created, uri: to }]);
  }

  // ----- Changes on the server -----

  watch(uri) {
    const key = uri.toString();
    const entry = this.watched.get(key) ?? { uri, count: 0, state: undefined };
    entry.count += 1;
    this.watched.set(key, entry);
    this.timer ??= setInterval(() => this.compareAll(), PAUSE);
    return new this.vscode.Disposable(() => {
      entry.count -= 1;
      if (entry.count === 0) this.watched.delete(key);
      if (this.watched.size === 0) {
        clearInterval(this.timer);
        this.timer = null;
      }
    });
  }

  async compareAll() {
    if (this.isComparing || !this.vscode.window.state.focused) return;
    this.isComparing = true;
    try {
      for (const entry of [...this.watched.values()]) await this.compare(entry);
    } finally {
      this.isComparing = false;
    }
  }

  async compare(entry) {
    const { Changed, Created, Deleted } = this.vscode.FileChangeType;
    const { Uri, FileType } = this.vscode;
    let state;
    try {
      const { type, mtime, size } = await this.stat(entry.uri);
      state = { text: `${mtime} ${size}` };
      const isFolder = (type & FileType.Directory) !== 0;
      if (isFolder && entry.state?.text === state.text) return;
      if (isFolder) {
        state.names = new Set((await this.readDirectory(entry.uri)).map(([name]) => name));
      }
    } catch (error) {
      // Without Ferro nothing is known about the server.
      if (error.code !== 'FileNotFound') return;
      state = { text: 'gone' };
    }
    const before = entry.state;
    entry.state = state;
    if (!before || before.text === state.text) return;
    if (state.names && before.names) {
      const tell = (type, names) =>
        this.tell(type, ...names.map((name) => Uri.joinPath(entry.uri, name)));
      tell(Created, [...state.names].filter((name) => !before.names.has(name)));
      tell(Deleted, [...before.names].filter((name) => !state.names.has(name)));
    } else if (state.text === 'gone') {
      this.tell(Deleted, entry.uri);
    } else {
      this.tell(before.text === 'gone' ? Created : Changed, entry.uri);
    }
  }
}

module.exports = { Files };
