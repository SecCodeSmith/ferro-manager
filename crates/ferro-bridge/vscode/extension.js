'use strict';
// The entry point: registers the files, the player and the commands.

const vscode = require('vscode');
const { Ferro } = require('./ferro');
const { Files } = require('./files');
const { Player } = require('./player');

/** Lets the person choose a server and a folder, and opens it. */
async function openFolder(ferro) {
  let servers = await ferro.list();
  if (servers.length === 0) {
    const start = 'Start Ferro';
    const text = 'No Ferro shares a server. Open one in Ferro, then press F9, C and V.';
    if ((await vscode.window.showInformationMessage(text, start)) === start) {
      await ferro.start();
    }
    return;
  }
  const names = servers.map((server) => server.address);
  const address = names.length === 1
    ? names[0]
    : await vscode.window.showQuickPick(names, { title: 'Server that is open in Ferro' });
  if (!address) return;
  const path = await vscode.window.showInputBox({
    title: `Folder on ${address}`,
    value: '/',
    validateInput: (text) => (text.startsWith('/') ? null : 'The path starts with /'),
  });
  if (!path) return;
  const uri = vscode.Uri.from({ scheme: 'ferro', authority: address, path });
  await vscode.commands.executeCommand('vscode.openFolder', uri);
}

async function showOutside(ferro, uri) {
  const target = uri ?? vscode.window.activeTextEditor?.document.uri;
  if (target?.scheme !== 'ferro') return;
  await vscode.env.openExternal(vscode.Uri.parse(await ferro.show(target), true));
}

function activate(context) {
  const ferro = new Ferro(vscode);
  const files = new Files(vscode, ferro);
  const command = (name, call) => vscode.commands.registerCommand(name, async (...given) => {
    try {
      await call(...given);
    } catch (error) {
      vscode.window.showErrorMessage(`Ferro: ${error.message}`);
    }
  });
  context.subscriptions.push(
    files,
    vscode.workspace.registerFileSystemProvider('ferro', files, { isCaseSensitive: true }),
    vscode.window.registerCustomEditorProvider('ferro.player', new Player(vscode, ferro), {
      supportsMultipleEditorsPerDocument: true,
    }),
    command('ferro.open', () => openFolder(ferro)),
    command('ferro.show', (uri) => showOutside(ferro, uri)),
  );
}

module.exports = { activate };
