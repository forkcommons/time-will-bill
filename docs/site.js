// Interactive tabs for screenshots and architecture diagrams plus accessible mobile navigation.

function initTabGroup(groupEl) {
  const buttons = Array.from(groupEl.querySelectorAll('[role="tab"]'));
  const panels = Array.from(groupEl.querySelectorAll('[role="tabpanel"]'));

  function activate(btn) {
    const targetId = btn.getAttribute('aria-controls');
    for (const b of buttons) {
      const active = b === btn;
      b.setAttribute('aria-selected', active ? 'true' : 'false');
      b.tabIndex = active ? 0 : -1;
    }
    for (const panel of panels) {
      panel.hidden = panel.id !== targetId;
    }
  }

  buttons.forEach((btn, idx) => {
    btn.addEventListener('click', () => activate(btn));
    btn.addEventListener('keydown', (e) => {
      let nextIdx = -1;
      if (e.key === 'ArrowRight') nextIdx = (idx + 1) % buttons.length;
      else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + buttons.length) % buttons.length;
      else if (e.key === 'Home') nextIdx = 0;
      else if (e.key === 'End') nextIdx = buttons.length - 1;
      if (nextIdx >= 0) {
        e.preventDefault();
        buttons[nextIdx].focus();
        activate(buttons[nextIdx]);
      }
    });
  });
}

function initNav() {
  const header = document.querySelector('.site-header');
  const toggle = document.getElementById('menu-toggle');
  const nav = document.getElementById('primary-nav');
  if (!header || !toggle || !nav) return;

  function setOpen(open) {
    header.classList.toggle('nav-open', open);
    toggle.setAttribute('aria-expanded', open ? 'true' : 'false');
  }

  toggle.addEventListener('click', () => {
    const open = toggle.getAttribute('aria-expanded') !== 'true';
    setOpen(open);
  });

  nav.querySelectorAll('a').forEach((link) => {
    link.addEventListener('click', () => setOpen(false));
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && header.classList.contains('nav-open')) {
      setOpen(false);
      toggle.focus();
    }
  });
}

document.querySelectorAll('[data-tabs]').forEach(initTabGroup);
initNav();
