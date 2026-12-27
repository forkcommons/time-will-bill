/**
 * Searchable cascading combobox with optional inline "Create ..." action.
 */

export interface PickerOptions {
  kind?: 'client' | 'project' | 'task' | string;
  canCreate?: boolean;
  placeholder?: string;
  onCreate?: (typedName: string) => void | Promise<void>;
  canCreateGuard?: () => boolean;
  canCreateGuardHint?: string;
}

export interface PickerHandle {
  refresh(): void;
  setCanCreate(value: boolean): void;
}

interface OptionEntry {
  value: string;
  label: string;
  disabled: boolean;
}

const CREATE_LABELS: Record<string, string> = {
  client: 'Create client',
  project: 'Create project',
  task: 'Create task',
};

const pickers = new WeakMap<HTMLSelectElement, PickerHandle>();

export function enhanceSelect(select: HTMLSelectElement | null, options: PickerOptions = {}): PickerHandle | null {
  if (!select || select.tagName !== 'SELECT') return null;
  const existing = pickers.get(select);
  if (existing) return existing;

  const kind = options.kind ?? select.getAttribute('data-searchable-select') ?? 'option';
  let canCreate = options.canCreate ?? select.getAttribute('data-can-create') === '1';

  select.dataset.pickerEnhanced = '1';
  select.classList.add('sr-only');
  select.setAttribute('aria-hidden', 'true');
  select.tabIndex = -1;

  const wrapper = document.createElement('div');
  wrapper.className = 'twb-picker relative';

  const input = document.createElement('input');
  input.type = 'text';
  input.className = 'twb-picker-input';
  input.setAttribute('autocomplete', 'off');
  input.setAttribute('role', 'combobox');
  input.setAttribute('aria-expanded', 'false');
  input.placeholder = options.placeholder ?? select.getAttribute('data-search-placeholder') ?? 'Type to search...';

  const list = document.createElement('ul');
  list.className = 'twb-picker-list hidden';
  list.setAttribute('role', 'listbox');

  const parent = select.parentNode;
  if (!parent) return null;
  parent.insertBefore(wrapper, select);
  wrapper.appendChild(input);
  wrapper.appendChild(list);
  wrapper.appendChild(select);

  function selectedLabel(): string {
    const opt = select?.options[select.selectedIndex];
    return opt ? (opt.textContent ?? '').trim() : '';
  }

  function readOptions(): OptionEntry[] {
    if (!select) return [];
    const entries: OptionEntry[] = [];
    for (let i = 0; i < select.options.length; i += 1) {
      const opt = select.options[i];
      if (!opt) continue;
      entries.push({
        value: opt.value,
        label: (opt.textContent ?? '').trim(),
        disabled: opt.disabled,
      });
    }
    return entries;
  }

  function closeList(): void {
    list.classList.add('hidden');
    input.setAttribute('aria-expanded', 'false');
  }

  function setValue(value: string, label: string): void {
    if (!select) return;
    select.value = value;
    input.value = label || selectedLabel();
    select.dispatchEvent(new Event('change', { bubbles: true }));
    closeList();
  }

  function renderList(query: string): void {
    const trimmed = query.trim();
    const q = trimmed.toLowerCase();
    const entries = readOptions();
    const filtered = entries.filter((entry) => !q || entry.label.toLowerCase().includes(q));

    list.innerHTML = '';
    if (filtered.length === 0 && !(canCreate && q)) {
      const empty = document.createElement('li');
      empty.className = 'twb-picker-empty';
      empty.textContent = 'No matches';
      list.appendChild(empty);
    }

    for (const entry of filtered) {
      const li = document.createElement('li');
      li.className = 'twb-picker-option';
      li.setAttribute('role', 'option');
      li.textContent = entry.label || '(empty)';
      if (entry.value === select?.value) li.classList.add('is-selected');
      if (entry.disabled) {
        li.setAttribute('aria-disabled', 'true');
        li.classList.add('is-disabled');
      } else {
        li.addEventListener('mousedown', (event) => {
          event.preventDefault();
          setValue(entry.value, entry.label);
        });
      }
      list.appendChild(li);
    }

    if (canCreate && q) {
      const exact = entries.some((entry) => entry.label.toLowerCase() === q);
      if (!exact) {
        const guardOk = typeof options.canCreateGuard !== 'function' || options.canCreateGuard();
        if (!guardOk) {
          const hint = document.createElement('li');
          hint.className = 'twb-picker-hint';
          hint.textContent = options.canCreateGuardHint ?? 'Select a project first';
          list.appendChild(hint);
        } else {
          const createLi = document.createElement('li');
          createLi.className = 'twb-picker-create';
          createLi.setAttribute('role', 'option');
          createLi.textContent = `${CREATE_LABELS[kind] ?? 'Create'} "${trimmed}"`;
          createLi.addEventListener('mousedown', (event) => {
            event.preventDefault();
            closeList();
            if (options.onCreate) void options.onCreate(trimmed);
          });
          list.appendChild(createLi);
        }
      }
    }

    list.classList.remove('hidden');
    input.setAttribute('aria-expanded', 'true');
  }

  input.value = selectedLabel();

  input.addEventListener('focus', () => {
    renderList(input.value === selectedLabel() ? '' : input.value);
  });
  input.addEventListener('input', () => renderList(input.value));
  input.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      closeList();
      input.value = selectedLabel();
    } else if (event.key === 'Enter' && !list.classList.contains('hidden')) {
      event.preventDefault();
      const createRow = list.querySelector<HTMLLIElement>('.twb-picker-create');
      const first = list.querySelector<HTMLLIElement>('.twb-picker-option');
      if (createRow && !first) {
        createRow.dispatchEvent(new Event('mousedown'));
      } else if (first) {
        first.dispatchEvent(new Event('mousedown'));
      }
    }
  });

  input.addEventListener('blur', () => {
    setTimeout(() => {
      input.value = selectedLabel();
      closeList();
    }, 150);
  });

  document.addEventListener('click', (event) => {
    if (event.target instanceof Node && !wrapper.contains(event.target)) closeList();
  });

  select.addEventListener('change', () => {
    input.value = selectedLabel();
  });

  const handle: PickerHandle = {
    refresh(): void {
      input.value = selectedLabel();
    },
    setCanCreate(value: boolean): void {
      canCreate = value;
    },
  };
  pickers.set(select, handle);
  return handle;
}
