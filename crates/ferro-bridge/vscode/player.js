'use strict';
// Plays videos and music while they come from the server.

const { randomBytes } = require('crypto');

const SOUNDS = /\.(mp3|m4a|aac|flac|wav|ogg|oga|opus)$/i;

function writePage(address, isSound) {
  const secret = randomBytes(16).toString('hex');
  const { origin } = new URL(address);
  const rules = `default-src 'none'; media-src ${origin}; script-src 'nonce-${secret}'; `
    + `style-src 'nonce-${secret}'`;
  const element = isSound ? 'audio' : 'video';
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${rules}">
<style nonce="${secret}">
  html, body { height: 100%; margin: 0; }
  body { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; }
  video { max-width: 100%; max-height: calc(100% - 60px); background: #000; }
  audio { width: min(600px, 90%); }
  button { color: var(--vscode-button-foreground); background: var(--vscode-button-background);
    border: none; padding: 6px 14px; cursor: pointer; font: inherit; }
  p { margin: 0; }
  [hidden] { display: none; }
</style>
</head>
<body>
<${element} id="player" controls autofocus src="${address}"></${element}>
<p id="problem" hidden>VS Code cannot play this kind of file.</p>
<button id="outside">Open in browser or player</button>
<script nonce="${secret}">
  const api = acquireVsCodeApi();
  const player = document.getElementById('player');
  player.addEventListener('error', () => {
    document.getElementById('problem').hidden = false;
    player.hidden = true;
  });
  document.getElementById('outside').addEventListener('click', () => {
    player.pause();
    api.postMessage('outside');
  });
</script>
</body>
</html>`;
}

class Player {
  constructor(vscode, ferro) {
    this.vscode = vscode;
    this.ferro = ferro;
  }

  openCustomDocument(uri) {
    return { uri, dispose() {} };
  }

  async resolveCustomEditor({ uri }, { webview }) {
    webview.options = { enableScripts: true, localResourceRoots: [] };
    const address = await this.ferro.show(uri);
    webview.onDidReceiveMessage(async (word) => {
      if (word !== 'outside') return;
      // Another address, because this one can be too old.
      const { Uri, env } = this.vscode;
      await env.openExternal(Uri.parse(await this.ferro.show(uri), true));
    });
    webview.html = writePage(address, SOUNDS.test(uri.path));
  }
}

module.exports = { Player };
