// The menu is a <details> box on phones. On wide screens it is always open.
const menu = document.querySelector('.menu');
const wide = matchMedia('(min-width: 56rem)');
const fit = () => { menu.open = wide.matches; };
wide.addEventListener('change', fit);
fit();
menu.addEventListener('click', (e) => { if (!wide.matches && e.target.closest('a')) menu.open = false; });
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !wide.matches && menu.open) { menu.open = false; menu.querySelector('summary').focus(); }
});
