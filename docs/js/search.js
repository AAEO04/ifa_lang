/**
 * Client-Side Search for Ifá-Lang Docs
 * Uses auto-generated window.IFA_SEARCH_INDEX (docs/js/search-index.js)
 * with diacritic folding, heading-weighted ranking, arrow-key navigation,
 * and aria-live status announcements.
 */
(function () {
    function foldDiacritics(str) {
        return (str || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
    }

    function escapeHtml(str) {
        return String(str)
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;');
    }

    function scoreItem(item, rawQuery, terms) {
        const title = foldDiacritics(item.title);
        const headings = foldDiacritics(item.headings || '');
        const content = foldDiacritics(item.content || '');
        const combined = title + ' ' + headings + ' ' + content;

        for (const t of terms) {
            if (!combined.includes(t)) return 0;
        }

        let score = 1;
        if (title === rawQuery) score += 100;
        else if (title.startsWith(rawQuery)) score += 60;
        else if (title.includes(rawQuery)) score += 40;
        if (headings.includes(rawQuery)) score += 20;

        for (const t of terms) {
            if (title.includes(t)) score += 15;
            if (headings.includes(t)) score += 8;
            if (content.includes(t)) score += 4;
        }
        return score;
    }

    function initSearch() {
        const searchInput = document.getElementById('doc-search');
        const resultsContainer = document.getElementById('search-results');
        const statusEl = document.getElementById('search-status');
        const searchIndex = Array.isArray(window.IFA_SEARCH_INDEX) ? window.IFA_SEARCH_INDEX : [];

        if (!searchInput || !resultsContainer) return;

        let activeIndex = -1;

        function setExpanded(expanded) {
            searchInput.setAttribute('aria-expanded', expanded ? 'true' : 'false');
        }

        function closeResults() {
            resultsContainer.style.display = 'none';
            activeIndex = -1;
            searchInput.removeAttribute('aria-activedescendant');
            setExpanded(false);
        }

        function announce(msg) {
            if (statusEl) {
                statusEl.textContent = msg;
            }
        }

        function updateActive(items) {
            items.forEach((el, idx) => {
                const isActive = idx === activeIndex;
                el.classList.toggle('active', isActive);
                el.setAttribute('aria-selected', isActive ? 'true' : 'false');
                if (isActive) {
                    searchInput.setAttribute('aria-activedescendant', el.id);
                    el.scrollIntoView({ block: 'nearest' });
                }
            });
            if (activeIndex < 0) {
                searchInput.removeAttribute('aria-activedescendant');
            }
        }

        function displayResults(results) {
            activeIndex = -1;
            searchInput.removeAttribute('aria-activedescendant');

            if (results.length === 0) {
                resultsContainer.innerHTML = '<div class="no-results" role="option" aria-disabled="true">No results found</div>';
                resultsContainer.style.display = 'block';
                setExpanded(true);
                announce('No results found');
                return;
            }

            const shown = results.slice(0, 20);
            const root = window.IFA_DOCS ? window.IFA_DOCS.ROOT : './';
            resultsContainer.innerHTML = shown.map((item, idx) => `
                <a href="${root}${escapeHtml(item.href)}" id="search-opt-${idx}" role="option" aria-selected="false" class="search-result-item">
                    <div class="result-title">${escapeHtml(item.title)}</div>
                </a>
            `).join('');
            resultsContainer.style.display = 'block';
            setExpanded(true);
            announce(`${results.length} result${results.length === 1 ? '' : 's'} available`);
        }

        searchInput.addEventListener('input', (e) => {
            const rawQuery = foldDiacritics(e.target.value.trim());

            if (rawQuery.length < 2) {
                closeResults();
                announce('');
                return;
            }

            const terms = rawQuery.split(/\s+/).filter(Boolean);
            const results = searchIndex
                .map(item => ({ item, score: scoreItem(item, rawQuery, terms) }))
                .filter(entry => entry.score > 0)
                .sort((a, b) => b.score - a.score)
                .map(entry => entry.item);

            displayResults(results);
        });

        searchInput.addEventListener('keydown', (e) => {
            const items = Array.from(resultsContainer.querySelectorAll('.search-result-item'));
            if (e.key === 'ArrowDown') {
                if (items.length === 0) return;
                e.preventDefault();
                activeIndex = (activeIndex + 1) % items.length;
                updateActive(items);
            } else if (e.key === 'ArrowUp') {
                if (items.length === 0) return;
                e.preventDefault();
                activeIndex = activeIndex <= 0 ? items.length - 1 : activeIndex - 1;
                updateActive(items);
            } else if (e.key === 'Enter') {
                if (items.length === 0) return;
                e.preventDefault();
                const target = activeIndex >= 0 ? items[activeIndex] : items[0];
                if (target) target.click();
            } else if (e.key === 'Escape') {
                closeResults();
            }
        });

        document.addEventListener('click', (e) => {
            if (!e.target.closest('.nav-search')) {
                closeResults();
            }
        });
    }

    if (document.getElementById('doc-search')) {
        initSearch();
    } else {
        const observer = new MutationObserver(() => {
            if (document.getElementById('doc-search')) {
                initSearch();
                observer.disconnect();
            }
        });
        observer.observe(document.body, { childList: true, subtree: true });
    }
})();
