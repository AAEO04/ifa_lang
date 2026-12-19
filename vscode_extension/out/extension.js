"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.activate = activate;
exports.deactivate = deactivate;
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");
const vscode_1 = require("vscode");
const node_1 = require("vscode-languageclient/node");
const child_process_1 = require("child_process");
let client;
let outputChannel;
function activate(context) {
    outputChannel = vscode.window.createOutputChannel('Ifa-Lang');
    outputChannel.appendLine('Ifa-Lang extension activating...');
    const config = vscode_1.workspace.getConfiguration('ifa');
    const lspEnabled = config.get('languageServer.enable', true);
    // Register commands
    registerCommands(context);
    // Start LSP if enabled (provides diagnostics, completions, hover, symbols, and formatting)
    if (lspEnabled) {
        startLanguageServer(context);
    }
    // Register Debug Adapter
    const factory = new IfaDebugAdapterDescriptorFactory();
    context.subscriptions.push(vscode.debug.registerDebugAdapterDescriptorFactory('ifa', factory));
    // Register Debug Configuration Provider
    context.subscriptions.push(vscode.debug.registerDebugConfigurationProvider('ifa', new IfaDebugConfigurationProvider()));
    outputChannel.appendLine('Ifa-Lang extension activated');
}
function registerCommands(context) {
    // Run current file
    context.subscriptions.push(vscode.commands.registerCommand('ifa.run', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'ifa') {
            vscode.window.showErrorMessage('Open an .ifa file first');
            return;
        }
        await editor.document.save();
        const filePath = editor.document.fileName;
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa');
        terminal.show();
        terminal.sendText(`${ifaPath} run "${filePath}"`);
    }));
    // Run in WASM sandbox
    context.subscriptions.push(vscode.commands.registerCommand('ifa.runSandboxWasm', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'ifa') {
            vscode.window.showErrorMessage('Open an .ifa file first');
            return;
        }
        await editor.document.save();
        const filePath = editor.document.fileName;
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa (WASM Sandbox)');
        terminal.show();
        terminal.sendText(`${ifaPath} run "${filePath}" --sandbox=wasm`);
    }));
    // Run in native sandbox
    context.subscriptions.push(vscode.commands.registerCommand('ifa.runSandboxNative', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'ifa') {
            vscode.window.showErrorMessage('Open an .ifa file first');
            return;
        }
        await editor.document.save();
        const filePath = editor.document.fileName;
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa (Native Sandbox)');
        terminal.show();
        terminal.sendText(`${ifaPath} run "${filePath}" --sandbox=native`);
    }));
    // Open REPL
    context.subscriptions.push(vscode.commands.registerCommand('ifa.repl', () => {
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa REPL');
        terminal.show();
        terminal.sendText(`${ifaPath} repl`);
    }));
    // Format document (delegates to LSP when enabled, falls back to CLI)
    context.subscriptions.push(vscode.commands.registerCommand('ifa.format', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'ifa')
            return;
        if (client) {
            await vscode.commands.executeCommand('editor.action.formatDocument');
            return;
        }
        await editor.document.save();
        const filePath = editor.document.fileName;
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        try {
            (0, child_process_1.execFileSync)(ifaPath, ['fmt', filePath], { timeout: 10000 });
            vscode.window.showInformationMessage('Syntactic harmony restored!');
        }
        catch (error) {
            vscode.window.showErrorMessage(`Format failed: ${error.stderr?.toString() || error.message}`);
        }
    }));
    // Check file & inferred effects
    context.subscriptions.push(vscode.commands.registerCommand('ifa.check', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'ifa') {
            vscode.window.showErrorMessage('Open an .ifa file first');
            return;
        }
        await editor.document.save();
        const filePath = editor.document.fileName;
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa Check');
        terminal.show();
        terminal.sendText(`${ifaPath} check --effects "${filePath}"`);
    }));
    // Run tests
    context.subscriptions.push(vscode.commands.registerCommand('ifa.test', () => {
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa Test');
        terminal.show();
        terminal.sendText(`${ifaPath} test`);
    }));
    // Build native binary
    context.subscriptions.push(vscode.commands.registerCommand('ifa.build', async () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor || editor.document.languageId !== 'ifa') {
            vscode.window.showErrorMessage('Open an .ifa file first');
            return;
        }
        await editor.document.save();
        const filePath = editor.document.fileName;
        const ifaPath = vscode_1.workspace.getConfiguration('ifa').get('path', 'ifa');
        const terminal = vscode.window.createTerminal('Ifa Build');
        terminal.show();
        terminal.sendText(`${ifaPath} build "${filePath}"`);
    }));
    // Restart language server
    context.subscriptions.push(vscode.commands.registerCommand('ifa.restartServer', async () => {
        if (client) {
            await client.stop();
        }
        startLanguageServer(context);
        vscode.window.showInformationMessage('Ifa language server restarted');
    }));
}
function startLanguageServer(context) {
    const config = vscode_1.workspace.getConfiguration('ifa');
    const serverPath = config.get('languageServer.path');
    // Find ifa executable
    const ifaPath = serverPath || findIfaExecutable();
    try {
        const traceLevel = config.get('trace.server', 'off');
        const serverOptions = {
            run: {
                command: ifaPath,
                args: ['lsp'],
                transport: node_1.TransportKind.stdio
            },
            debug: {
                command: ifaPath,
                args: ['lsp'],
                transport: node_1.TransportKind.stdio
            }
        };
        const clientOptions = {
            documentSelector: [
                { scheme: 'file', language: 'ifa' }
            ],
            synchronize: {
                fileEvents: vscode_1.workspace.createFileSystemWatcher('**/*.ifa')
            },
            outputChannel: outputChannel,
            traceOutputChannel: outputChannel
        };
        client = new node_1.LanguageClient('ifa-lang', 'Ifa Language Server', serverOptions, clientOptions);
        // Set trace level from configuration
        client.setTrace(traceLevel);
        client.start().then(() => {
            outputChannel.appendLine('Ifa language server started');
        }).catch((error) => {
            outputChannel.appendLine(`Language server failed: ${error}`);
            vscode.window.showWarningMessage('Ifa language server not available. Syntax highlighting only.');
        });
        context.subscriptions.push(client);
    }
    catch (error) {
        outputChannel.appendLine(`Error starting language server: ${error}`);
    }
}
function findIfaExecutable() {
    // Check common locations for ifa binary before falling back to PATH
    const possiblePaths = [
        'C:\\Program Files\\ifa-lang\\bin\\ifa.exe',
        'C:\\ifa-lang\\bin\\ifa.exe',
        '/usr/local/bin/ifa',
        '/usr/bin/ifa',
        path.join(process.env.HOME || process.env.USERPROFILE || '', '.ifa', 'bin', process.platform === 'win32' ? 'ifa.exe' : 'ifa')
    ];
    for (const candidate of possiblePaths) {
        if (candidate && fs.existsSync(candidate)) {
            return candidate;
        }
    }
    return 'ifa';
}
function deactivate() {
    if (!client) {
        return undefined;
    }
    return client.stop();
}
class IfaDebugConfigurationProvider {
    resolveDebugConfiguration(folder, debugConfiguration) {
        // If no program is specified, default to the active editor
        if (!debugConfiguration.program) {
            const editor = vscode.window.activeTextEditor;
            if (editor && editor.document.languageId === 'ifa') {
                debugConfiguration.program = editor.document.fileName;
            }
        }
        return debugConfiguration;
    }
}
class IfaDebugAdapterDescriptorFactory {
    createDebugAdapterDescriptor(session, executable) {
        const config = vscode_1.workspace.getConfiguration('ifa');
        const ifaPath = config.get('path', 'ifa');
        // Use the program path from launch config if available
        const program = session.configuration.program;
        const args = ['debug'];
        if (program) {
            args.push('--file', program);
        }
        return new vscode.DebugAdapterExecutable(ifaPath, args);
    }
}
//# sourceMappingURL=extension.js.map