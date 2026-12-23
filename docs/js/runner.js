/**
 * Book example runner.
 *
 * Enhances every `.code-example` block on a book page with a "Run" button.
 * Executes the displayed source with the shipped WASM build of the VM
 * (docs/assets/pkg/ifa_wasm.js, same module the playground uses) and renders
 * the live output below the block. The documented output stays untouched —
 * this is an extra "try it" affordance, not the verified expectation.
 *
 * The expected output shown on the page is verified in CI by the
 * `book_examples` test target against the native binary; this script only
 * lets a reader run the same snippet in the browser.
 */
let wasm = null;

async function loadWasm() {
    if (wasm) return wasm;
    const pkgUrl = new URL('../assets/pkg/ifa_wasm.js', import.meta.url).href;
    const mod = await import(pkgUrl);
    await mod.default();
    wasm = mod;
    return wasm;
}

function addRunButton(block) {
    const codeEl = block.querySelector('pre code');
    if (!codeEl) return;

    const header = block.querySelector('.code-header');
    if (!header) return;
    if (header.querySelector('.run-btn')) return;

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'run-btn';
    btn.textContent = '▶ Run';
    btn.title = 'Run this example in your browser (WASM)';
    btn.style.cssText =
        'margin-left:auto;background:transparent;border:1px solid var(--border);' +
        'color:var(--green);font:inherit;font-size:0.7rem;padding:0.1rem 0.5rem;' +
        'border-radius:4px;cursor:pointer;';
    header.style.display = 'flex';
    header.style.alignItems = 'center';
    header.appendChild(btn);

    let out = null;
    const ensureOut = () => {
        if (out) return out;
        out = document.createElement('div');
        out.className = 'run-output';
        out.style.cssText =
            'border-left:3px solid var(--green);background:var(--bg-code);' +
            'padding:0.5rem 0.75rem;margin:0.25rem 0 0.75rem 0;font-size:0.78rem;' +
            'white-space:pre-wrap;';
        block.insertAdjacentElement('afterend', out);
        return out;
    };

    btn.addEventListener('click', async () => {
        const target = ensureOut();
        btn.disabled = true;
        btn.textContent = '…';
        try {
            const mod = await loadWasm();
            const res = mod.run_code(codeEl.textContent);
            if (res.success) {
                target.style.borderLeftColor = 'var(--green)';
                target.textContent = res.output && res.output.length
                    ? res.output
                    : '(ran successfully — no output)';
            } else {
                target.style.borderLeftColor = 'var(--amber)';
                target.textContent = res.error || 'Execution failed';
            }
        } catch (err) {
            target.style.borderLeftColor = 'var(--amber)';
            target.textContent = 'Could not load the browser VM: ' + err;
        } finally {
            btn.disabled = false;
            btn.textContent = '▶ Run';
        }
    });
}

function enhance() {
    document.querySelectorAll('.code-example').forEach(addRunButton);
}

if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', enhance);
} else {
    enhance();
}
