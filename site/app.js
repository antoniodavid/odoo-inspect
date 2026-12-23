(() => {
  'use strict';

  // --- Copy button (Invoker Commands with delegated click fallback) ---
  const timers = new WeakMap();
  let lastMessage = '';

  function legacyCopy(text) {
    const previousFocus = document.activeElement;
    const field = Object.assign(document.createElement('textarea'), { value: text });
    field.setAttribute('readonly', '');
    field.style.cssText = 'position:fixed;inset-block-start:0;opacity:0';
    document.body.append(field);
    field.select();
    try {
      return document.execCommand('copy');
    } finally {
      field.remove();
      previousFocus?.focus({ preventScroll: true });
    }
  }

  function report(button, ok) {
    const tip = button.nextElementSibling;
    if (!tip) return;
    clearTimeout(timers.get(button));
    button.removeAttribute('data-copied');
    button.removeAttribute('data-failed');
    let message = ok ? 'Copied' : 'Copy failed';
    if (message === lastMessage) message += '\u00A0';
    lastMessage = message;
    tip.textContent = '';
    void button.offsetWidth;
    button.setAttribute(ok ? 'data-copied' : 'data-failed', '');
    requestAnimationFrame(() => {
      tip.textContent = message;
    });
    timers.set(
      button,
      setTimeout(() => {
        button.removeAttribute('data-copied');
        button.removeAttribute('data-failed');
        tip.textContent = '';
      }, 2000),
    );
  }

  async function copy(button, target) {
    const text = target.matches('input, textarea') ? target.value : target.innerText.trim();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      report(button, true);
    } catch {
      report(button, legacyCopy(text));
    }
  }

  if ('CommandEvent' in window) {
    document.addEventListener(
      'command',
      (event) => {
        if (event.command === '--copy' && event.source && event.target) {
          copy(event.source, event.target);
        }
      },
      true,
    );
  } else {
    document.addEventListener('click', (event) => {
      if (event.defaultPrevented) return;
      const button = event.target.closest('button[command="--copy"]');
      if (!button) return;
      const target = document.getElementById(button.getAttribute('commandfor'));
      if (target) copy(button, target);
    });
  }

  // --- Accessible tabs (focusgroup when supported + keyboard fallback + beforematch) ---
  const hasFocusGroup = Object.hasOwn(HTMLElement.prototype, 'focusGroup');

  for (const container of document.querySelectorAll('[data-tabs]')) {
    const tablist = container.querySelector('[role="tablist"]');
    const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
    const panels = Array.from(container.querySelectorAll('[role="tabpanel"]'));

    function selectTab(selected, moveFocus = false) {
      for (const tab of tabs) {
        const isSelected = tab === selected;
        tab.setAttribute('aria-selected', String(isSelected));
        tab.toggleAttribute('focusgroupstart', isSelected);
        if (!hasFocusGroup) {
          tab.tabIndex = isSelected ? 0 : -1;
        }
      }
      for (const panel of panels) {
        const active = panel.getAttribute('aria-labelledby') === selected.id;
        if (active) {
          panel.removeAttribute('hidden');
          panel.tabIndex = 0;
        } else {
          panel.hidden = 'until-found';
          panel.removeAttribute('tabindex');
        }
      }
      selected.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      if (moveFocus) selected.focus();
    }

    // Initialize fallback roving tabindex if native focusgroup is unavailable
    if (!hasFocusGroup) {
      for (const tab of tabs) {
        tab.tabIndex = tab.getAttribute('aria-selected') === 'true' ? 0 : -1;
      }
    }

    tablist.addEventListener('click', (event) => {
      const tab = event.target.closest('[role="tab"]');
      if (tab && tabs.includes(tab)) selectTab(tab);
    });

    tablist.addEventListener('focusin', (event) => {
      const tab = event.target.closest('[role="tab"]');
      if (tab && tabs.includes(tab) && tab.getAttribute('aria-selected') !== 'true') {
        selectTab(tab);
      }
    });

    if (!hasFocusGroup) {
      tablist.addEventListener('keydown', (event) => {
        const current = tabs.indexOf(document.activeElement);
        if (current === -1) return;
        let next = -1;
        if (event.key === 'ArrowRight') next = (current + 1) % tabs.length;
        else if (event.key === 'ArrowLeft') next = (current - 1 + tabs.length) % tabs.length;
        else if (event.key === 'Home') next = 0;
        else if (event.key === 'End') next = tabs.length - 1;
        if (next !== -1) {
          event.preventDefault();
          selectTab(tabs[next], true);
        }
      });
    }

    for (const panel of panels) {
      panel.addEventListener('beforematch', () => {
        const owner = tabs.find((t) => t.id === panel.getAttribute('aria-labelledby'));
        if (owner) selectTab(owner);
      });
    }
  }

  // --- Command table category filter + search ---
  const filterBtns = Array.from(document.querySelectorAll('.filter-btn'));
  const searchInput = document.getElementById('cmd-search');
  const rows = Array.from(document.querySelectorAll('#cmd-tbody tr'));
  const emptyMsg = document.getElementById('cmd-empty');
  let activeCat = 'all';

  function applyCommandFilter() {
    const query = (searchInput?.value || '').trim().toLowerCase();
    let visible = 0;
    for (const row of rows) {
      const catOk = activeCat === 'all' || row.dataset.cat === activeCat;
      const textOk = !query || row.textContent.toLowerCase().includes(query);
      const show = catOk && textOk;
      row.hidden = !show;
      if (show) visible++;
    }
    if (emptyMsg) emptyMsg.hidden = visible > 0;
  }

  for (const btn of filterBtns) {
    btn.addEventListener('click', () => {
      activeCat = btn.dataset.cat || 'all';
      for (const other of filterBtns) {
        other.setAttribute('aria-pressed', String(other === btn));
      }
      applyCommandFilter();
    });
  }

  searchInput?.addEventListener('input', applyCommandFilter);
})();
