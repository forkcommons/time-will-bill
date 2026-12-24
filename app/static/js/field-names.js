/*
 * Names for fields and buttons that have none, for people who use a screen reader.
 *
 * Many old pages have a visible word next to a field that is not tied to it, and buttons with only
 * a picture. A name in the template always wins: this script only fills gaps.
 */
(function () {
    'use strict';

    var ICONS = {
        'fa-chevron-left': 'Previous', 'fa-arrow-left': 'Back', 'fa-chevron-right': 'Next', 'fa-arrow-right': 'Next',
        'fa-times': 'Clear', 'fa-xmark': 'Close', 'fa-paper-plane': 'Send', 'fa-trash': 'Delete', 'fa-trash-alt': 'Delete',
        'fa-edit': 'Edit', 'fa-pen': 'Edit', 'fa-plus': 'Add', 'fa-search': 'Search', 'fa-filter': 'Filter',
        'fa-play': 'Start', 'fa-stop': 'Stop', 'fa-pause': 'Pause', 'fa-eye': 'View', 'fa-download': 'Download',
        'fa-copy': 'Copy', 'fa-sync': 'Refresh', 'fa-sync-alt': 'Refresh', 'fa-ellipsis-v': 'More', 'fa-ellipsis-h': 'More'
    };

    function words(node) {
        return node ? (node.innerText || node.textContent || '').replace(/\s+/g, ' ').replace(/\s*\*$/, '').trim() : '';
    }

    function named(el) {
        if (el.getAttribute('aria-label') || el.getAttribute('aria-labelledby') || el.title) { return true; }
        return !!(el.labels && Array.prototype.some.call(el.labels, words));
    }

    function labelFor(id) {
        return id ? words(document.querySelector('label[for="' + CSS.escape(id) + '"]')) : '';
    }

    function fieldName(el) {
        // A date box is a second field that the date picker puts after the real one
        var before = el.previousElementSibling;
        if (!el.id && before && before.matches('input, select')) {
            var real = labelFor(before.id) || before.getAttribute('aria-label');
            if (real) { return real; }
        }
        if (el.type === 'checkbox') {
            if (/all/i.test(el.id) || el.closest('thead')) { return 'Select all'; }
            var row = el.closest('tr, li, [data-task-id], .card');
            var link = row && row.querySelector('a');
            if (row) { return ('Select ' + words(link || row).slice(0, 60)).trim(); }
        }
        var box = el.parentElement;
        for (var i = 0; box && i < 3; i += 1, box = box.parentElement) {
            var labels = box.querySelectorAll('label, legend');
            if (labels.length === 1 && words(labels[0])) { return words(labels[0]); }
            if (labels.length > 1) { break; }
        }
        if (el.placeholder) { return el.placeholder; }
        return (el.name || el.id || '').replace(/\[\]$/, '').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ').trim();
    }

    function buttonName(el) {
        var icon = el.querySelector('i[class*="fa-"]');
        if (!icon) { return el.classList.contains('more') ? 'More' : ''; }
        for (var i = 0; i < icon.classList.length; i += 1) {
            if (ICONS[icon.classList[i]]) { return ICONS[icon.classList[i]]; }
        }
        return '';
    }

    function fill() {
        document.querySelectorAll('input:not([type=hidden]):not([type=submit]):not([type=button]), select, textarea').forEach(function (el) {
            if (named(el)) { return; }
            var name = fieldName(el);
            if (name) { el.setAttribute('aria-label', name); }
        });
        document.querySelectorAll('button, a[href]').forEach(function (el) {
            var hidden = el.innerText !== undefined && !el.innerText.trim() ? words(el) : '';
            if (hidden && !named(el)) { el.setAttribute('aria-label', hidden); return; } // words that a small screen hides
            if (named(el) || words(el) || el.querySelector('img[alt]:not([alt=""])')) { return; }
            var name = buttonName(el);
            if (name) { el.setAttribute('aria-label', name); }
        });
        document.querySelectorAll('iframe:not([title])').forEach(function (el) { el.title = 'Preview'; });
        document.querySelectorAll('.overflow-auto, .overflow-x-auto').forEach(function (el) {
            var scrolls = el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1;
            if (scrolls && !el.hasAttribute('tabindex') && !el.querySelector('a, button, input, select, textarea')) { el.tabIndex = 0; }
        });
    }

    var waiting = false;
    function later() {
        if (waiting) { return; }
        waiting = true;
        setTimeout(function () { waiting = false; fill(); }, 150);
    }

    function start() {
        fill();
        new MutationObserver(later).observe(document.body, { childList: true, subtree: true });
    }

    if (document.readyState === 'loading') { document.addEventListener('DOMContentLoaded', start); } else { start(); }
})();
