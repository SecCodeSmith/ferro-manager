'use strict';
// Finds the running Ferro and talks to it.

const { spawn } = require('child_process');
const fs = require('fs/promises');
const http = require('http');
const os = require('os');
const path = require('path');

const LONGEST_START = 120_000;

/** An answer that is no success. */
class Refused extends Error {
  constructor(status, text) {
    super(text || `Ferro answered with ${status}.`);
    this.status = status;
  }
}

/** The folders where Ferro can leave its note. */
function listFolders() {
  const home = os.homedir();
  const folders = process.platform === 'win32'
    ? [process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, 'Ferro')]
    : [
      process.env.XDG_STATE_HOME && path.join(process.env.XDG_STATE_HOME, 'ferro'),
      // VS Code from Flatpak has another folder in the variable.
      path.join(home, '.local', 'state', 'ferro'),
    ];
  return [...new Set(folders.filter(Boolean))].map((folder) => path.join(folder, 'bridge'));
}

/** Writes a path for an address. */
function encode(text) {
  return text.split('/').map(encodeURIComponent).join('/');
}

function wait(time) {
  return new Promise((done) => setTimeout(done, time));
}

class Ferro {
  constructor(vscode) {
    this.vscode = vscode;
    this.agent = new http.Agent({ keepAlive: true, maxSockets: 8 });
    /** The servers by address in small letters, because VS Code changes them in addresses. */
    this.known = new Map();
    this.question = null;
  }

  /** Every server that a running Ferro shares. */
  async list() {
    const servers = new Map();
    for (const folder of listFolders()) {
      const names = await fs.readdir(folder).catch(() => []);
      for (const name of names.filter((name) => /^\d+\.json$/.test(name))) {
        try {
          const note = JSON.parse(await fs.readFile(path.join(folder, name), 'utf8'));
          if (note.version !== 1) continue;
          await this.send(note.port, 'GET', `/${note.token}/`);
          for (const { address, path } of note.servers) {
            servers.set(address.toLowerCase(), { address, port: note.port, base: path });
          }
        } catch {
          // This Ferro has ended.
        }
      }
    }
    this.known = servers;
    return [...servers.values()];
  }

  send(port, method, target, { headers = {}, body } = {}) {
    return new Promise((done, fail) => {
      const options = {
        host: '127.0.0.1', port, method, path: target, agent: this.agent,
        headers: { ...headers, 'Content-Length': body ? body.length : 0 },
      };
      const request = http.request(options, (answer) => {
        const parts = [];
        answer.on('data', (part) => parts.push(part));
        answer.on('error', fail);
        answer.on('end', () => {
          const content = Buffer.concat(parts);
          if (!answer.complete) fail(new Error('The connection of Ferro broke off.'));
          else if (answer.statusCode < 300) done(content);
          else fail(new Refused(answer.statusCode, content.toString('utf8')));
        });
      });
      request.on('error', fail);
      request.end(body);
    });
  }

  async find(authority) {
    const name = authority.toLowerCase();
    if (!this.known.has(name)) await this.list();
    const server = this.known.get(name);
    if (!server) {
      this.askToStart(authority);
      throw new Refused(503, `Ferro does not share ${authority}.`);
    }
    return server;
  }

  /** Sends a request about one item. */
  async ask(method, uri, query = '', options = {}) {
    for (let again = false; ; again = true) {
      const server = await this.find(uri.authority);
      const target = server.base + encode(uri.path) + (query && `?${query}`);
      const headers = { ...options.headers };
      if (options.target) {
        headers.Destination = server.base + encode(options.target.path);
      }
      try {
        return await this.send(server.port, method, target, { ...options, headers });
      } catch (error) {
        // Ferro was started again and has another address now.
        const isGone = ['ECONNREFUSED', 'ECONNRESET', 'EPIPE'].includes(error.code);
        if (again || !isGone) throw error;
        this.known.clear();
      }
    }
  }

  /** The address of one file for a browser or player. */
  async show(uri) {
    return JSON.parse(await this.ask('POST', uri, 'view')).url;
  }

  /** Offers to start Ferro. One question is enough, even if many files are asked for. */
  askToStart(authority) {
    this.question ??= (async () => {
      const start = 'Start Ferro';
      const text = `${authority} is not open in Ferro. Files appear when Ferro shares it.`;
      const { window } = this.vscode;
      if ((await window.showWarningMessage(text, start)) === start) {
        await this.start(authority);
        await this.waitFor(authority);
      }
    })()
      .catch((error) => this.vscode.window.showErrorMessage(`Ferro: ${error.message}`))
      .finally(() => { this.question = null; });
  }

  async waitFor(authority) {
    const end = Date.now() + LONGEST_START;
    while (Date.now() < end) {
      await wait(1000);
      await this.list();
      if (this.known.has(authority.toLowerCase())) {
        await this.vscode.commands.executeCommand('workbench.files.action.refreshFilesExplorer');
        return;
      }
    }
  }

  /** Starts the app with a window, or the one for the terminal if there is no other. */
  async start(server) {
    const chosen = this.vscode.workspace.getConfiguration('ferro').get('program');
    const given = server ? ['--share', '--connect', server] : ['--share'];
    const programs = chosen ? [chosen] : ['ferro'];
    if (!chosen && process.platform === 'win32' && process.env.LOCALAPPDATA) {
      programs.push(path.join(process.env.LOCALAPPDATA, 'Programs', 'Ferro', 'ferro.exe'));
    }
    for (const program of programs) {
      const isStarted = await new Promise((done) => {
        const child = spawn(program, given, { detached: true, stdio: 'ignore' });
        child.on('error', () => done(false));
        child.on('spawn', () => { child.unref(); done(true); });
      });
      if (isStarted) return;
    }
    if (chosen) throw new Error(`${chosen} did not start. Look at the setting ferro.program.`);
    const terminal = this.vscode.window.createTerminal({
      name: 'Ferro', shellPath: 'ferro-console', shellArgs: given, cwd: this.vscode.Uri.file(os.homedir()),
    });
    terminal.show();
  }
}

module.exports = { Ferro, Refused };
