/**
 * Ifá-Lang Site-Wide Browser VM Runner & Terminal Drawer.
 *
 * Enhances runnable `.ifa` code blocks (`.code-example` in the book and
 * `.code-container` / `<pre>` blocks across the rest of the site) with:
 *   1. Gated "▶ Run" (skips bash/toml/json/rust/no-run blocks).
 *   2. Honest "Native CLI only" badge for `data-env="native"` blocks.
 *   3. A shared, lazy-loaded collapsible bottom Terminal drawer ("✎ Edit" /
 *      floating "Terminal" toggle) powered by `docs/assets/pkg/ifa_wasm.js`.
 */
let wasm = null;
let drawerState = null;

const NON_IFA_LANGS = new Set([
    'bash', 'sh', 'shell', 'zsh', 'powershell', 'ps1', 'cmd', 'console',
    'output', 'text', 'plain', 'toml', 'json', 'yaml', 'yml', 'rust', 'rs',
    'js', 'javascript', 'ts', 'typescript', 'python', 'py', 'html', 'css',
    'pest', 'ebnf', 'diff', 'sql',
]);

async function loadWasm() {
    if (wasm) return wasm;
    const pkgUrl = new URL('../assets/pkg/ifa_wasm.js', import.meta.url).href;
    const mod = await import(pkgUrl);
    await mod.default();
    wasm = mod;
    return wasm;
}

function detectLanguage(block, codeEl) {
    const explicit = block.dataset?.lang || codeEl.dataset?.lang;
    if (explicit) return explicit.toLowerCase();
    for (const el of [codeEl, block]) {
        for (const cls of el.classList) {
            if (cls.startsWith('language-')) return cls.slice(9).toLowerCase();
            if (cls.startsWith('lang-')) return cls.slice(5).toLowerCase();
        }
    }
    return '';
}

function looksLikeShellSnippet(text) {
    const firstLine = (text || '').trim().split(/\r?\n/, 1)[0]?.trim() || '';
    return /^(?:\$\s+|#\s*expect:|ifa\s+(?:run|check|fmt|test|build|pack|oja|babalawo|lsp|repl|disasm|doc|deploy)|cargo\s+|git\s+|npm\s+|pnpm\s+|wasm-pack\s+)/.test(firstLine);
}

function isNativeOnly(block, codeEl) {
    return (
        block.dataset?.env === 'native' ||
        codeEl.dataset?.env === 'native' ||
        block.hasAttribute('data-native-only') ||
        codeEl.hasAttribute('data-native-only')
    );
}

function isRunnableIfa(block, codeEl) {
    if (block.hasAttribute('data-no-run') || codeEl.hasAttribute('data-no-run')) {
        return false;
    }
    const lang = detectLanguage(block, codeEl);
    if (NON_IFA_LANGS.has(lang)) {
        return false;
    }
    if (lang === 'ifa' || lang === 'ifalang' || lang === 'ifa-lang') {
        return true;
    }
    return !looksLikeShellSnippet(codeEl.textContent);
}

async function executeInto(source, outEl, statusBtn) {
    if (statusBtn) {
        statusBtn.disabled = true;
        statusBtn.dataset.prevText = statusBtn.textContent;
        statusBtn.textContent = '…';
    }
    try {
        const mod = await loadWasm();
        const res = mod.run_code(source);
        if (res.success) {
            outEl.style.borderLeftColor = 'var(--green, #4af626)';
            outEl.style.color = 'var(--text, #e6edf3)';
            outEl.textContent = res.output && res.output.length
                ? res.output
                : '(ran successfully — no output)';
        } else {
            outEl.style.borderLeftColor = 'var(--amber, #f59e0b)';
            outEl.style.color = '#fbbf24';
            outEl.textContent = res.error || 'Execution failed';
        }
    } catch (err) {
        outEl.style.borderLeftColor = 'var(--amber, #f59e0b)';
        outEl.style.color = '#fbbf24';
        outEl.textContent = 'Could not load the browser VM: ' + err;
    } finally {
        if (statusBtn) {
            statusBtn.disabled = false;
            statusBtn.textContent = statusBtn.dataset.prevText || '▶ Run';
        }
    }
}

function ensureTerminalDrawer() {
    if (drawerState) return drawerState;

    const drawer = document.createElement('section');
    drawer.id = 'ifa-terminal-drawer';
    drawer.setAttribute('aria-label', 'Ifá-Lang Browser Terminal');
    drawer.style.cssText =
        'position:fixed;left:0;right:0;bottom:0;z-index:9999;display:none;' +
        'flex-direction:column;background:var(--bg-card, #0f1419);' +
        'border-top:2px solid var(--green, #4af626);' +
        'box-shadow:0 -8px 30px rgba(0,0,0,0.45);max-height:55vh;' +
        'font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;';

    const bar = document.createElement('div');
    bar.style.cssText =
        'display:flex;align-items:center;gap:0.5rem;padding:0.45rem 0.9rem;' +
        'background:rgba(0,0,0,0.35);border-bottom:1px solid var(--border, #26303d);' +
        'font-size:0.8rem;color:var(--text, #e6edf3);';

    const title = document.createElement('strong');
    title.textContent = 'Ifá Terminal (WASM)';
    title.style.marginRight = 'auto';

    const runBtn = document.createElement('button');
    runBtn.type = 'button';
    runBtn.textContent = '▶ Run';
    runBtn.style.cssText =
        'background:transparent;border:1px solid var(--green, #4af626);' +
        'color:var(--green, #4af626);padding:0.2rem 0.65rem;border-radius:4px;cursor:pointer;font:inherit;';

    const clearBtn = document.createElement('button');
    clearBtn.type = 'button';
    clearBtn.textContent = 'Clear';
    clearBtn.style.cssText =
        'background:transparent;border:1px solid var(--border, #26303d);' +
        'color:var(--dim, #9ca3af);padding:0.2rem 0.55rem;border-radius:4px;cursor:pointer;font:inherit;';

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.textContent = '✕';
    closeBtn.title = 'Close terminal';
    closeBtn.style.cssText =
        'background:transparent;border:1px solid var(--border, #26303d);' +
        'color:var(--dim, #9ca3af);padding:0.2rem 0.5rem;border-radius:4px;cursor:pointer;font:inherit;';

    bar.append(title, runBtn, clearBtn, closeBtn);

    const body = document.createElement('div');
    body.style.cssText =
        'display:grid;grid-template-columns:1fr 1fr;gap:0.75rem;padding:0.75rem;' +
        'overflow:auto;min-height:190px;';

    const editor = document.createElement('textarea');
    editor.spellcheck = false;
    editor.placeholder = 'Irosu.fo("Bàwo ni, Ayé!");';
    editor.style.cssText =
        'width:100%;min-height:165px;resize:vertical;background:var(--bg-code, #0b0f14);' +
        'color:var(--text, #e6edf3);border:1px solid var(--border, #26303d);' +
        'border-radius:6px;padding:0.65rem;font:inherit;font-size:0.82rem;line-height:1.45;';

    const output = document.createElement('pre');
    output.textContent = 'Click "▶ Run" (or press Ctrl+Enter) to execute in the browser VM.';
    output.style.cssText =
        'margin:0;min-height:165px;overflow:auto;white-space:pre-wrap;word-break:break-word;' +
        'background:var(--bg-code, #0b0f14);color:var(--dim, #9ca3af);' +
        'border:1px solid var(--border, #26303d);border-left:3px solid var(--green, #4af626);' +
        'border-radius:6px;padding:0.65rem;font:inherit;font-size:0.82rem;line-height:1.45;';

    body.append(editor, output);
    drawer.append(bar, body);
    document.body.appendChild(drawer);

    const triggerRun = () => executeInto(editor.value, output, runBtn);
    runBtn.addEventListener('click', triggerRun);
    editor.addEventListener('keydown', (e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
            e.preventDefault();
            triggerRun();
        }
    });
    clearBtn.addEventListener('click', () => {
        output.textContent = '';
        output.style.borderLeftColor = 'var(--green, #4af626)';
    });
    closeBtn.addEventListener('click', () => {
        drawer.style.display = 'none';
    });

    drawerState = { drawer, editor, output, runBtn };
    return drawerState;
}

function openTerminal(initialCode, autoRun = false) {
    const state = ensureTerminalDrawer();
    if (typeof initialCode === 'string' && initialCode.length > 0) {
        state.editor.value = initialCode;
    } else if (!state.editor.value) {
        state.editor.value = 'Irosu.fo("Bàwo ni, Ayé!");';
    }
    state.drawer.style.display = 'flex';
    state.editor.focus();
    if (autoRun) {
        executeInto(state.editor.value, state.output, state.runBtn);
    }
}

function addFloatingTerminalToggle() {
    if (document.getElementById('ifa-terminal-fab')) return;
    const fab = document.createElement('button');
    fab.id = 'ifa-terminal-fab';
    fab.type = 'button';
    fab.textContent = '>_ Terminal';
    fab.title = 'Open interactive Ifá-Lang browser terminal';
    fab.style.cssText =
        'position:fixed;right:1rem;bottom:1rem;z-index:9998;' +
        'background:var(--bg-card, #0f1419);color:var(--green, #4af626);' +
        'border:1px solid var(--green, #4af626);border-radius:999px;' +
        'padding:0.4rem 0.85rem;font-size:0.78rem;cursor:pointer;' +
        'box-shadow:0 4px 14px rgba(0,0,0,0.35);';
    fab.addEventListener('click', () => openTerminal());
    document.body.appendChild(fab);
}

function styleHeaderBtn(btn, color) {
    btn.type = 'button';
    btn.style.cssText =
        `background:transparent;border:1px solid var(--border, #26303d);color:${color};` +
        'font:inherit;font-size:0.7rem;padding:0.12rem 0.5rem;border-radius:4px;cursor:pointer;';
}

function enhanceBlock(block, header, codeEl, insertAfterEl) {
    if (!header || !codeEl || header.dataset.ifaRunnerAttached === '1') return;
    header.dataset.ifaRunnerAttached = '1';

    if (isNativeOnly(block, codeEl)) {
        const badge = document.createElement('span');
        badge.className = 'native-only-badge';
        badge.textContent = 'Native CLI only';
        badge.title = 'Requires native `ifa run` (filesystem, network, or subprocess)';
        badge.style.cssText =
            'margin-left:auto;color:var(--dim, #9ca3af);border:1px solid var(--border, #26303d);' +
            'font-size:0.68rem;padding:0.1rem 0.45rem;border-radius:4px;';
        header.style.display = 'flex';
        header.style.alignItems = 'center';
        header.style.gap = '0.4rem';
        header.appendChild(badge);
        return;
    }

    if (!isRunnableIfa(block, codeEl)) return;

    const editBtn = document.createElement('button');
    editBtn.className = 'edit-terminal-btn';
    editBtn.textContent = '✎ Terminal';
    editBtn.title = 'Open and edit in the browser terminal';
    styleHeaderBtn(editBtn, 'var(--dim, #9ca3af)');
    editBtn.style.marginLeft = 'auto';
    editBtn.addEventListener('click', () => openTerminal(codeEl.textContent, false));

    const runBtn = document.createElement('button');
    runBtn.className = 'run-btn';
    runBtn.textContent = '▶ Run';
    runBtn.title = 'Run this example in your browser (WASM)';
    styleHeaderBtn(runBtn, 'var(--green, #4af626)');

    let out = null;
    const ensureOut = () => {
        if (out) return out;
        out = document.createElement('div');
        out.className = 'run-output';
        out.style.cssText =
            'border-left:3px solid var(--green, #4af626);background:var(--bg-code, #0b0f14);' +
            'padding:0.5rem 0.75rem;margin:0.25rem 0 0.75rem 0;font-size:0.78rem;' +
            'white-space:pre-wrap;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;';
        (insertAfterEl || block).insertAdjacentElement('afterend', out);
        return out;
    };

    runBtn.addEventListener('click', () => {
        const target = ensureOut();
        executeInto(codeEl.textContent, target, runBtn);
    });

    header.style.display = 'flex';
    header.style.alignItems = 'center';
    header.style.gap = '0.4rem';
    header.append(editBtn, runBtn);
}

function enhance() {
    document.querySelectorAll('.code-example').forEach((block) => {
        enhanceBlock(
            block,
            block.querySelector('.code-header'),
            block.querySelector('pre code') || block.querySelector('pre'),
            block
        );
    });

    document.querySelectorAll('.code-container').forEach((container) => {
        if (container.closest('.code-example')) return;
        const pre = container.querySelector('pre');
        const codeEl = pre?.querySelector('code') || pre;
        enhanceBlock(
            container,
            container.querySelector('.code-action-header'),
            codeEl,
            container
        );
    });

    addFloatingTerminalToggle();
}

window.IFA_RUNNER = { enhance, openTerminal };

if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', enhance);
} else {
    enhance();
}
