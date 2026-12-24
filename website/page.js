// The menu is a <details> box on phones. On wide screens it is always open.
const menu = document.querySelector('.menu');
const wide = matchMedia('(min-width: 64rem)');
const fit = () => { menu.open = wide.matches; };
wide.addEventListener('change', fit);
fit();
menu.addEventListener('click', (e) => { if (!wide.matches && e.target.closest('a')) menu.open = false; });
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !wide.matches && menu.open) { menu.open = false; menu.querySelector('summary').focus(); }
});

// The four screens become tabs. Without JavaScript they are all shown, one below the other.
const gallery = document.querySelector('.gallery');
const shots = [...gallery.children];
const bar = document.createElement('div');
bar.className = 'tabs';
bar.setAttribute('role', 'tablist');
bar.setAttribute('aria-label', 'Screens');
const show = (n, focus) => shots.forEach((shot, i) => {
  const tab = bar.children[i];
  shot.hidden = i !== n;
  tab.setAttribute('aria-selected', i === n);
  tab.tabIndex = i === n ? 0 : -1;
  if (focus && i === n) tab.focus();
});
shots.forEach((shot, i) => {
  const tab = document.createElement('button');
  Object.assign(tab, { type: 'button', id: `tab-${i}`, textContent: shot.dataset.tab });
  shot.id = `screen-${i}`;
  tab.setAttribute('role', 'tab');
  tab.setAttribute('aria-controls', shot.id);
  shot.setAttribute('role', 'tabpanel');
  shot.setAttribute('aria-labelledby', tab.id);
  tab.addEventListener('click', () => show(i));
  tab.addEventListener('keydown', (e) => {
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: shots.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    show((to + shots.length) % shots.length, true);
  });
  bar.append(tab);
});
gallery.before(bar);
show(0);
