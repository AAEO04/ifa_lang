/**
 * Dynamic Navigation System for Ifá-Lang Docs
 * Solves the relative path problem by calculating paths at runtime
 */

(function () {
    // Calculate path to docs root based on current page location
    function getBasePath() {
        const path = window.location.pathname;
        const host = window.location.hostname;

        // GitHub Pages: aaeo04.github.io/ifa_lang/...
        // The /ifa_lang/ folder IS the docs root
        if (host === 'github.io' || host.endsWith('.github.io')) {
            // Count depth from the repo root (first segment after host)
            const segments = path.split('/').filter(s => s && !s.endsWith('.html'));
            // segments[0] is 'ifa_lang', so depth = segments.length - 1
            const depth = Math.max(0, segments.length - 1);
            return '../'.repeat(depth) || './';
        }

        // Local development: file:///path/to/ifa_lang/docs/...
        const segments = path.split('/').filter(s => s && !s.endsWith('.html'));

        // Find 'docs' in the path and count depth after it
        const docsIndex = segments.findIndex(s => s === 'docs');
        if (docsIndex === -1) {
            // Check if /docs/ exists in the path (e.g. file:///.../docs/...)
            const docsPos = path.lastIndexOf('/docs/');
            if (docsPos !== -1) {
                const htmlPath = path.substring(docsPos + 6);
                const depth = htmlPath.split('/').filter(Boolean).length - 1;
                return '../'.repeat(Math.max(0, depth)) || './';
            }
            // If not found, and we are serving via HTTP/HTTPS, the depth is the number of path segments
            // because the root of the server is the docs directory.
            if (window.location.protocol.startsWith('http')) {
                const depth = segments.length;
                return '../'.repeat(depth) || './';
            }
            // Fallback for file:// opened without 'docs' in the path
            const htmlPath = path.substring(Math.max(0, path.lastIndexOf('/') + 1));
            const depth = htmlPath.split('/').length - 1;
            return '../'.repeat(depth) || './';
        }

        const depth = segments.length - docsIndex - 1;
        return '../'.repeat(depth) || './';
    }

    const ROOT = getBasePath();

    function icon(name) {
        const paths = {
            book: '<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>',
            code: '<polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/>',
            list: '<line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><line x1="3" y1="6" x2="3.01" y2="6"/><line x1="3" y1="12" x2="3.01" y2="12"/><line x1="3" y1="18" x2="3.01" y2="18"/>',
            cpu: '<rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6"/><line x1="9" y1="1" x2="9" y2="4"/><line x1="15" y1="1" x2="15" y2="4"/><line x1="9" y1="20" x2="9" y2="23"/><line x1="15" y1="20" x2="15" y2="23"/><line x1="20" y1="9" x2="23" y2="9"/><line x1="20" y1="14" x2="23" y2="14"/><line x1="1" y1="9" x2="4" y2="9"/><line x1="1" y1="14" x2="4" y2="14"/>',
            play: '<polygon points="5 3 19 12 5 21 5 3"/>',
            users: '<path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>',
            terminal: '<polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/>',
            shield: '<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>',
            box: '<path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/>',
            zap: '<polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>',
            file: '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/>',
            help: '<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><line x1="12" y1="17" x2="12.01" y2="17"/>',
            lock: '<rect x="3" y="11" width="18" height="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
            spark: '<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>'
        };
        const d = paths[name] || paths.file;
        return `<svg class="ifa-icon" viewBox="0 0 24 24" aria-hidden="true">${d}</svg>`;
    }

    // Navigation structure (6 user-intent groups)
    const navItems = [
        {
            label: `${icon('book')}Learn`,
            items: [
                { href: 'book/index.html', label: `${icon('book')}The Ifá-Lang Book` },
                { href: 'book/vol1/index.html', label: `${icon('book')}Vol I — The Language` },
                { href: 'book/vol1/ch03-installing-ifa-lang.html', label: `${icon('terminal')}Installation` },
                { href: 'book/vol1/ch05-hello-world.html', label: `${icon('play')}Your First Program` },
                { href: 'book/vol1/ch06-20-minute-tour.html', label: `${icon('zap')}The 20-Minute Tour` },
                { href: 'book/vol4/index.html', label: `${icon('box')}Vol IV — Building Software` },
                { href: 'reference/migrating-from-python.html', label: `${icon('code')}Python Migration` },
                { href: 'reference/migrating-from-javascript.html', label: `${icon('code')}JS Migration` }
            ]
        },
        {
            label: `${icon('code')}Language`,
            items: [
                { href: 'book/vol1/ch07-lexical-structure.html', label: `${icon('code')}Syntax & Keywords` },
                { href: 'book/vol1/ch09-data-types.html', label: `${icon('box')}Data Types` },
                { href: 'book/vol1/ch16-protocol-oriented-design.html', label: `${icon('box')}Protocols & Enums` },
                { href: 'book/vol1/ch18-error-handling.html', label: `${icon('shield')}Errors & Assertions` },
                { href: 'book/vol1/ch19-opon-ebo-and-epochs.html', label: `${icon('cpu')}Memory (Opon & Ebo)` },
                { href: 'book/vol1/ch24-concurrency-osa.html', label: `${icon('zap')}Concurrency (Osa)` },
                { href: 'book/vol1/ch26-metaprogramming.html', label: `${icon('terminal')}Directives & Macros` },
                { href: 'language/philosophy.html', label: `${icon('spark')}Philosophy` },
                { href: 'language/ajose.html', label: `${icon('zap')}Àjọṣe Reactivity` }
            ]
        },
        {
            label: `${icon('list')}Reference`,
            items: [
                { href: 'book/vol2/index.html', label: `${icon('list')}Vol II — Reference Home` },
                { href: 'book/vol2/ch30-stdlib-odu.html', label: `${icon('book')}Standard Library by Odù` },
                { href: 'domains/index.html', label: `${icon('list')}16 Odù Domains` },
                { href: 'book/vol2/ch28-keywords.html', label: `${icon('code')}Keyword Reference` },
                { href: 'book/vol2/ch32-grammar.html', label: `${icon('file')}Annotated Grammar` },
                { href: 'book/vol2/ch34-cli-reference.html', label: `${icon('terminal')}CLI Reference` },
                { href: 'book/vol2/ch33-diagnostics.html', label: `${icon('shield')}Diagnostic Index` },
                { href: 'book/vol2/ch35-bytecode-opcodes.html', label: `${icon('cpu')}Bytecode & Opcodes` },
                { href: 'reference/comparison.html', label: `${icon('list')}Language Comparison` }
            ]
        },
        {
            label: `${icon('cpu')}Architecture`,
            items: [
                { href: 'book/vol3/index.html', label: `${icon('cpu')}Vol III — Runtime Home` },
                { href: 'book/vol3/ch41-execution-pipeline.html', label: `${icon('box')}Execution Pipeline` },
                { href: 'book/vol3/ch42-ifavm.html', label: `${icon('zap')}The IfaVM` },
                { href: 'book/vol3/ch43-opon-and-flight-recorder.html', label: `${icon('cpu')}Opon & Flight Recorder` },
                { href: 'book/vol3/ch45-esu-capabilities.html', label: `${icon('shield')}Èṣù Capabilities` },
                { href: 'book/vol3/ch46-witness-and-replay.html', label: `${icon('file')}Witness Chains & Replay` },
                { href: 'book/vol3/ch48-execution-tiers.html', label: `${icon('box')}Execution Tiers` },
                { href: 'dev/crate-map.html', label: `${icon('box')}Crate Map` },
                { href: 'book/vol5/index.html', label: `${icon('book')}Vol V — Formal Model` }
            ]
        },
        {
            label: `${icon('play')}Examples`,
            items: [
                { href: 'examples/examples.html', label: `${icon('book')}Examples Gallery` },
                { href: 'playground.html', label: `${icon('play')}Playground` },
                { href: 'examples/use-cases/index.html', label: `${icon('terminal')}Use Cases` },
                { href: 'examples/showcase-life.html', label: `${icon('spark')}Life Simulation` }
            ]
        },
        {
            label: `${icon('users')}Community`,
            items: [
                { href: 'community/community.html', label: `${icon('users')}Community Hub` },
                { href: 'faq.html', label: `${icon('help')}FAQ` },
                { href: 'community/contributing.html', label: `${icon('users')}Contributing` },
                { href: 'community/babalawo.html', label: `${icon('shield')}Babalawo` },
                { href: 'community/changelog.html', label: `${icon('list')}Changelog` },
                { href: 'maintainers/index.html', label: `${icon('lock')}Maintainers` }
            ]
        }
    ];

    // Build navigation HTML
    function buildNav() {
        let html = `
      <a href="#main-content" class="skip-link">Skip to main content</a>
      <header class="nav-header">
        <div class="nav-container">
          <a href="${ROOT}index.html" class="nav-logo">
            ${icon('spark')}
            <span>Ifá-Lang</span>
          </a>
          
          <div class="nav-search">
            <input type="text" id="doc-search" placeholder="Search docs..." aria-label="Search documentation" role="combobox" aria-autocomplete="list" aria-expanded="false" aria-controls="search-results">
            <div id="search-results" class="search-results" role="listbox" aria-label="Search results"></div>
            <div id="search-status" class="sr-only" aria-live="polite" aria-atomic="true"></div>
          </div>

          <button class="nav-toggle" onclick="toggleNav()" aria-label="Toggle navigation menu" aria-expanded="false">☰</button>
          <nav role="navigation" aria-label="Main navigation">
            <ul class="nav-menu" id="nav-menu">
    `;

        for (const section of navItems) {
            html += `
              <li class="nav-dropdown">
                <a href="#" aria-haspopup="true" aria-expanded="false" onclick="toggleDropdown(event, this)">${section.label}</a>
                <div class="nav-dropdown-content">
      `;
            for (const item of section.items) {
                html += `          <a href="${ROOT}${item.href}">${item.label}</a>\n`;
            }
            html += `        </div>
              </li>
      `;
        }

        html += `
            </ul>
          </nav>
          <div class="lang-toggle nav-lang-toggle" aria-label="Code keyword dialect">
            <button type="button" class="toggle-yoruba active" onclick="if (window.setLang) setLang('yoruba')">Yoruba</button>
            <button type="button" class="toggle-english" onclick="if (window.setLang) setLang('english')">English</button>
          </div>
        </div>
      </header>
    `;

        return html;
    }

    // Toggle mobile nav
    window.toggleNav = function () {
        const menu = document.getElementById('nav-menu');
        const btn = document.querySelector('.nav-toggle');
        const isOpen = menu.classList.toggle('nav-open');

        // Update ARIA state
        if (btn) {
            btn.setAttribute('aria-expanded', isOpen);
        }

        // Close all dropdowns when closing menu
        if (!isOpen) {
            document.querySelectorAll('.nav-dropdown').forEach(d => {
                d.classList.remove('dropdown-open');
                const toggle = d.querySelector('a[aria-expanded]');
                if (toggle) toggle.setAttribute('aria-expanded', 'false');
            });
        }
    };

    // Toggle mobile dropdown
    window.toggleDropdown = function (event, element) {
        // Only use click behavior on mobile
        if (window.innerWidth > 768) return;

        event.preventDefault();
        event.stopPropagation();

        const dropdown = element.closest('.nav-dropdown');
        const isOpen = dropdown.classList.contains('dropdown-open');

        // Close all other dropdowns
        document.querySelectorAll('.nav-dropdown').forEach(d => {
            d.classList.remove('dropdown-open');
            const toggle = d.querySelector('a[aria-expanded]');
            if (toggle) toggle.setAttribute('aria-expanded', 'false');
        });

        // Toggle this one
        if (!isOpen) {
            dropdown.classList.add('dropdown-open');
            element.setAttribute('aria-expanded', 'true');
        }
    };

    // Build breadcrumbs from path
    function buildBreadcrumbs() {
        const list = document.querySelector('.breadcrumb-list');
        if (!list) return;

        const path = window.location.pathname;
        const segments = path.replace(/\.html$/, '').split('/').filter(Boolean);

        // Find the docs root segment index
        const docsIdx = segments.indexOf('docs');
        if (docsIdx === -1) return;

        // Extract path segments after 'docs/' (exclude the filename itself)
        const dirSegments = segments.slice(docsIdx + 1, -1);
        const fileName = segments[segments.length - 1];

        // Build breadcrumb HTML
        const crumbs = [{ label: 'Home', href: ROOT + 'index.html' }];

        // Accumulate path for intermediate crumbs
        let accumulated = '';
        for (const seg of dirSegments) {
            accumulated += seg + '/';
            const label = breadcrumbLabel(seg);
            crumbs.push({ label, href: ROOT + accumulated + 'index.html' });
        }

        // Current page — get title from h1 or document
        const h1 = document.querySelector('h1');
        const pageLabel = h1 ? h1.textContent.trim() : (fileName || 'Page');
        crumbs.push({ label: pageLabel, href: null });

        // Render safely via DOM APIs (avoids innerHTML XSS)
        list.textContent = '';
        crumbs.forEach((c, i) => {
            const li = document.createElement('li');
            if (i > 0) {
                const sep = document.createElement('span');
                sep.className = 'breadcrumb-sep';
                sep.textContent = '›';
                li.appendChild(sep);
            }
            if (c.href) {
                const a = document.createElement('a');
                a.href = c.href;
                a.textContent = c.label;
                li.appendChild(a);
            } else {
                const span = document.createElement('span');
                span.className = 'current';
                span.textContent = c.label;
                li.appendChild(span);
            }
            list.appendChild(li);
        });
    }

    function breadcrumbLabel(seg) {
        const map = {
            'language': 'Language Reference',
            'domains': 'Domains',
            'infrastructure': 'Infrastructure',
            'infra': 'Infrastructure',
            'internals': 'Internals',
            'tutorials': 'Tutorials',
            'tour': 'Tour',
            'advanced': 'Advanced',
            'dev': 'Dev Docs',
            'maintainers': 'Maintainers',
            'community': 'Community',
            'examples': 'Examples',
            'use-cases': 'Use Cases',
            'deployment': 'Deployment',
            'reference': 'Reference',
            'tools': 'Tools',
            'getting-started': 'Getting Started',
            'api': 'API',
            'book': 'The Book',
            'vol1': 'Volume I',
            'vol2': 'Volume II',
            'vol3': 'Volume III',
            'vol4': 'Volume IV',
            'vol5': 'Volume V'
        };
        return map[seg] || seg.charAt(0).toUpperCase() + seg.slice(1);
    }

    // Insert navigation
    document.addEventListener('DOMContentLoaded', function () {
        const navPlaceholder = document.getElementById('nav-placeholder');
        if (navPlaceholder) {
            navPlaceholder.innerHTML = buildNav();

            // Load generated search index, then search UI script
            const indexScript = document.createElement('script');
            indexScript.src = ROOT + 'js/search-index.js';
            indexScript.onload = function () {
                const script = document.createElement('script');
                script.src = ROOT + 'js/search.js';
                document.body.appendChild(script);
            };
            indexScript.onerror = function () {
                const script = document.createElement('script');
                script.src = ROOT + 'js/search.js';
                document.body.appendChild(script);
            };
            document.body.appendChild(indexScript);
            // Load highlight script
            const highlightScript = document.createElement('script');
            highlightScript.src = ROOT + 'js/highlight.js';
            document.body.appendChild(highlightScript);
        }

        buildBreadcrumbs();

        // Ensure skip-link target #main-content exists
        if (!document.getElementById('main-content')) {
            const mainTarget = document.querySelector('main, .container, .terminal-body');
            if (mainTarget) {
                mainTarget.id = 'main-content';
                if (mainTarget.tagName !== 'MAIN' && !mainTarget.hasAttribute('role')) {
                    mainTarget.setAttribute('role', 'main');
                }
            }
        }

        // Mark active nav link with aria-current="page"
        const currentPath = window.location.pathname;
        document.querySelectorAll('.nav-dropdown-content a').forEach(a => {
            try {
                const linkPath = new URL(a.href, window.location.href).pathname;
                if (linkPath === currentPath) {
                    a.setAttribute('aria-current', 'page');
                }
            } catch (_) { }
        });

        // Escape key closes mobile nav, dropdowns, and search results
        document.addEventListener('keydown', function (e) {
            if (e.key !== 'Escape') return;
            const menu = document.getElementById('nav-menu');
            const btn = document.querySelector('.nav-toggle');
            if (menu && menu.classList.contains('nav-open')) {
                menu.classList.remove('nav-open');
                if (btn) btn.setAttribute('aria-expanded', 'false');
            }
            document.querySelectorAll('.nav-dropdown').forEach(d => {
                d.classList.remove('dropdown-open');
                const toggle = d.querySelector('a[aria-expanded]');
                if (toggle) toggle.setAttribute('aria-expanded', 'false');
            });
            const searchResults = document.getElementById('search-results');
            if (searchResults) searchResults.style.display = 'none';
        });

        // Inject Book quick-nav and on-page TOC on /book/ pages
        if (currentPath.includes('/book/')) {
            const body = document.querySelector('.terminal-body');
            const header = body ? body.querySelector('header') : null;
            if (body && header && !body.querySelector('.book-toc-bar')) {
                const bar = document.createElement('nav');
                bar.className = 'book-toc-bar';
                bar.setAttribute('aria-label', 'Book navigation');

                const vols = document.createElement('div');
                vols.className = 'book-toc-volumes';
                const volLinks = [
                    { href: 'book/index.html', label: 'Book Home', match: '/book/index.html' },
                    { href: 'book/vol1/index.html', label: 'Vol I', match: '/book/vol1/' },
                    { href: 'book/vol2/index.html', label: 'Vol II', match: '/book/vol2/' },
                    { href: 'book/vol3/index.html', label: 'Vol III', match: '/book/vol3/' },
                    { href: 'book/vol4/index.html', label: 'Vol IV', match: '/book/vol4/' },
                    { href: 'book/vol5/index.html', label: 'Vol V', match: '/book/vol5/' }
                ];
                volLinks.forEach(v => {
                    const a = document.createElement('a');
                    a.href = ROOT + v.href;
                    a.textContent = v.label;
                    if (currentPath.includes(v.match)) a.className = 'active-vol';
                    vols.appendChild(a);
                });
                bar.appendChild(vols);

                const headings = Array.from(body.querySelectorAll('h2'));
                if (headings.length > 0) {
                    const details = document.createElement('details');
                    details.className = 'book-toc-headings';
                    const summary = document.createElement('summary');
                    summary.textContent = `On this page (${headings.length} sections)`;
                    details.appendChild(summary);

                    const ul = document.createElement('ul');
                    headings.forEach((h, idx) => {
                        if (!h.id) {
                            h.id = 'sec-' + (idx + 1) + '-' + h.textContent.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
                        }
                        const li = document.createElement('li');
                        const a = document.createElement('a');
                        a.href = '#' + h.id;
                        a.textContent = h.textContent.replace(/#$/, '').trim();
                        li.appendChild(a);
                        ul.appendChild(li);
                    });
                    details.appendChild(ul);
                    bar.appendChild(details);
                }

                header.insertAdjacentElement('afterend', bar);
            }
        }

        // Load universal language switcher (for all pages with code)
        const langSwitcherStyle = document.createElement('link');
        langSwitcherStyle.rel = 'stylesheet';
        langSwitcherStyle.href = ROOT + 'js/language-switcher.css';
        document.head.appendChild(langSwitcherStyle);

        const langSwitcherScript = document.createElement('script');
        langSwitcherScript.src = ROOT + 'js/language-switcher.js';
        document.head.appendChild(langSwitcherScript);
    });

    // Export for use in other scripts
    window.getBasePath = getBasePath;
    window.IFA_DOCS = {
        ROOT: ROOT,
        getBasePath: getBasePath
    };
})();
