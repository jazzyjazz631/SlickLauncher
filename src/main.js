import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import './style.css';

const isTauri = Boolean(window.__TAURI_INTERNALS__);
const app = document.querySelector('#app');
const currentWindow = isTauri ? getCurrentWindow() : null;

const icons = {
  home: '<svg viewBox="0 0 24 24"><path d="m3.5 10 8.5-7 8.5 7v10a1 1 0 0 1-1 1h-5.3v-6.2H9.8V21H4.5a1 1 0 0 1-1-1z"/></svg>',
  instances: '<svg viewBox="0 0 24 24"><rect x="3.5" y="4" width="7" height="7" rx="1"/><rect x="13.5" y="4" width="7" height="7" rx="1"/><rect x="3.5" y="14" width="7" height="6" rx="1"/><rect x="13.5" y="14" width="7" height="6" rx="1"/></svg>',
  discover: '<svg viewBox="0 0 24 24"><circle cx="10.8" cy="10.8" r="6.8"/><path d="m16 16 4.5 4.5"/></svg>',
  mods: '<svg viewBox="0 0 24 24"><path d="M8 3.5v4M16 3.5v4M4 8h16M5 8v11a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V8M9 12v4m6-4v4"/></svg>',
  avatar: '<svg viewBox="0 0 24 24"><circle cx="12" cy="8" r="3.6"/><path d="M4.5 20c.7-4 3.2-6 7.5-6s6.8 2 7.5 6"/></svg>',
  audio: '<svg viewBox="0 0 24 24"><path d="M4 10v4m4-8v12m4-15v18m4-14v10m4-7v4"/></svg>',
  console: '<svg viewBox="0 0 24 24"><path d="m4 6 5 5-5 5m8 1h8"/></svg>',
  settings: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="m19.4 15 .1.1 1.1 1.8-1.6 2.8-2.1-.4a7.5 7.5 0 0 1-1.5.9l-.8 2h-3.2l-.8-2a7.5 7.5 0 0 1-1.5-.9l-2.1.4-1.6-2.8 1.1-1.8a7.4 7.4 0 0 1 0-1.8L5.3 11.4l1.6-2.8 2.1.4a7.5 7.5 0 0 1 1.5-.9l.8-2h3.2l.8 2a7.5 7.5 0 0 1 1.5.9l2.1-.4 1.6 2.8-1.1 1.8a7.4 7.4 0 0 1 0 1.8Z" transform="translate(-1 -1) scale(1.08)"/></svg>',
  plus: '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>',
  play: '<svg viewBox="0 0 24 24"><path d="m8 5 11 7-11 7z" fill="currentColor" stroke="none"/></svg>',
  folder: '<svg viewBox="0 0 24 24"><path d="M3.5 7a1.5 1.5 0 0 1 1.5-1.5h5l2 2H19A1.5 1.5 0 0 1 20.5 9v9.5H3.5z"/><path d="M3.5 9h17"/></svg>',
  arrow: '<svg viewBox="0 0 24 24"><path d="M5 12h14m-6-6 6 6-6 6"/></svg>',
  close: '<svg viewBox="0 0 24 24"><path d="m6 6 12 12M18 6 6 18"/></svg>',
  search: '<svg viewBox="0 0 24 24"><circle cx="10.8" cy="10.8" r="6.8"/><path d="m16 16 4.5 4.5"/></svg>',
  shield: '<svg viewBox="0 0 24 24"><path d="M12 3 19 6v5c0 4.5-2.7 7.8-7 10-4.3-2.2-7-5.5-7-10V6z"/><path d="m9 12 2 2 4-4"/></svg>',
  music: '<svg viewBox="0 0 24 24"><path d="M9 18V5l11-2v13M9 8l11-2"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/></svg>',
  chevron: '<svg viewBox="0 0 24 24"><path d="m9 18 6-6-6-6"/></svg>',
};

let state = {
  instances: [],
  localProfile: { username: 'Player', skinLookup: '', profileMode: 'offline' },
  preferences: { ramGb: 4, compactMode: false, reduceMotion: false },
};
let selectedInstanceId = null;
let activePage = 'home';
let activeSkinPreview = null;
let currentMods = [];
let latestSearch = [];
let eventLog = [];
let audioContext = null;
let audioOscillator = null;
let audioGain = null;
let audioPanner = null;
let modalOpen = false;
let minecraftAccount = null;
let installationStatuses = Object.create(null);
let authPolling = false;
let minecraftProgressUnlisten = null;

const escapeHtml = (value = '') => String(value).replace(/[&<>"']/g, (character) => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
})[character]);
const formatNumber = (value) => new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 }).format(value || 0);
const selectedInstance = () => state.instances.find((instance) => instance.id === selectedInstanceId) || state.instances[0] || null;
const loaderClass = (loader) => String(loader || 'vanilla').toLowerCase().replace(/[^a-z]/g, '');
const logEvent = (message, type = 'INFO') => {
  const time = new Date().toLocaleTimeString([], { hour12: false });
  eventLog.unshift({ time, type, message });
  eventLog = eventLog.slice(0, 100);
};

async function call(command, args = {}) {
  if (!isTauri) throw new Error('Open SlickLauncher as the desktop app to use this native feature.');
  return invoke(command, args);
}

async function loadState() {
  if (!isTauri) return;
  try {
    state = await call('get_app_state');
    selectedInstanceId = state.instances[0]?.id || null;
  } catch (error) {
    toast(String(error), 'error');
  }
}

function toast(message, type = 'info') {
  const region = document.querySelector('#toastRegion');
  if (!region) return;
  const node = document.createElement('div');
  node.className = `toast toast-${type}`;
  node.innerHTML = `<span class="toast-mark"></span><span>${escapeHtml(message)}</span>`;
  region.append(node);
  window.setTimeout(() => node.remove(), 3800);
}

function navItem(page, label, badge = '') {
  return `<button class="nav-item ${activePage === page ? 'active' : ''}" data-page="${page}">
    <span class="nav-icon">${icons[page] || icons.home}</span><span>${label}</span>${badge ? `<span class="nav-count">${badge}</span>` : ''}
  </button>`;
}

function topbarTitle() {
  const names = {
    home: ['Workspace', 'Home'], instances: ['Library', 'Instances'], discover: ['Marketplace', 'Discover'],
    mods: ['Library', 'Content manager'], appearance: ['Identity', 'Avatar studio'], audio: ['Studio', 'Audio lab'],
    console: ['Diagnostics', 'Console'], settings: ['Preferences', 'Settings'],
  };
  const [parent, child] = names[activePage] || names.home;
  return `<div class="breadcrumb"><span>${parent}</span>${icons.chevron}<strong>${child}</strong></div>`;
}

function sidebarAvatarMarkup() {
  if (activeSkinPreview?.portraitDataUrl) {
    return `<img src="${activeSkinPreview.portraitDataUrl}" alt="${escapeHtml(activeSkinPreview.username || 'Player')} avatar"/>`;
  }
  return escapeHtml((state.localProfile?.username || 'P').slice(0, 1).toUpperCase());
}

function shell() {
  app.innerHTML = `
    <div class="app-frame">
      <aside class="sidebar">
        <div class="brand-lockup" data-page="home">
          <div class="brand-mark"><img src="/assets-logo.png" alt="SlickLauncher mark" /></div>
          <div class="brand-wordmark"><strong>SLICK</strong><span>LAUNCHER</span></div>
        </div>
        <div class="sidebar-caption">WORKSPACE</div>
        <nav class="primary-nav">
          ${navItem('home', 'Overview')}
          ${navItem('instances', 'Instances', String(state.instances.length || ''))}
          ${navItem('discover', 'Discover')}
          ${navItem('mods', 'Content manager')}
        </nav>
        <div class="sidebar-caption sidebar-caption-spaced">PERSONAL</div>
        <nav class="primary-nav">
          ${navItem('appearance', 'Avatar studio')}
          ${navItem('audio', 'Audio lab')}
        </nav>
        <div class="sidebar-caption sidebar-caption-spaced">SYSTEM</div>
        <nav class="primary-nav">
          ${navItem('console', 'Console')}
          ${navItem('settings', 'Settings')}
        </nav>
        <div class="sidebar-spacer"></div>
        <div class="sidebar-footnote"><span class="status-dot"></span><span>LOCAL WORKSPACE</span><span class="footnote-version">0.6.0</span></div>
        <button class="profile-chip" data-page="appearance">
          <span class="profile-avatar" id="sidebarAvatar">${sidebarAvatarMarkup()}</span>
          <span class="profile-meta"><strong>${escapeHtml(state.localProfile?.username || 'Player')}</strong><small>Local profile</small></span>
          ${icons.chevron}
        </button>
      </aside>
      <main class="main-area">
        <header class="topbar">
          <div class="topbar-left">${topbarTitle()}</div>
          <div class="topbar-right">
            <div class="system-pill"><span class="status-dot"></span> ALL SYSTEMS IDLE</div>
            <label class="global-search">${icons.search}<input id="globalSearch" type="search" placeholder="Search workspace" autocomplete="off"/><kbd>⌘ K</kbd></label>
            <div class="window-actions">
              <button aria-label="Minimize" data-window="minimize">−</button>
              <button aria-label="Maximize" data-window="maximize">□</button>
              <button aria-label="Close" data-window="close">×</button>
            </div>
          </div>
        </header>
        <section id="pageContent" class="page-content"></section>
      </main>
    </div>
    <div id="downloadProgress" class="download-progress is-hidden" role="status" aria-live="polite">
      <div class="download-progress-head"><strong id="downloadProgressTitle">Preparing Minecraft</strong><span id="downloadProgressPercent">0%</span></div>
      <div class="download-progress-track"><span id="downloadProgressFill"></span></div>
      <div id="downloadProgressDetail" class="download-progress-detail">Connecting to Mojang…</div>
    </div>
    <div id="modalRoot"></div>
    <div id="toastRegion" class="toast-region" aria-live="polite"></div>
  `;
  bindShellEvents();
  renderPage();
}

function bindShellEvents() {
  document.querySelector('.topbar')?.addEventListener('mousedown', async (event) => {
    if (!currentWindow || event.target.closest('button, input, select, label')) return;
    try { await currentWindow.startDragging(); } catch { /* Browser preview or unsupported window manager. */ }
  });
  document.querySelectorAll('[data-page]').forEach((button) => {
    button.addEventListener('click', () => navigate(button.dataset.page));
  });
  document.querySelectorAll('[data-window]').forEach((button) => {
    button.addEventListener('click', async () => {
      if (!currentWindow) return;
      try {
        if (button.dataset.window === 'minimize') await currentWindow.minimize();
        if (button.dataset.window === 'maximize') await currentWindow.toggleMaximize();
        if (button.dataset.window === 'close') await currentWindow.close();
      } catch (error) { toast(String(error), 'error'); }
    });
  });
  const globalSearch = document.querySelector('#globalSearch');
  globalSearch?.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      navigate('discover');
      setTimeout(() => {
        const input = document.querySelector('#modSearch');
        if (input) { input.value = globalSearch.value; input.focus(); }
      }, 30);
    }
  });
  window.addEventListener('keydown', (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      globalSearch?.focus();
    }
    if (event.key === 'Escape' && modalOpen) closeModal();
  });
}

function navigate(page) {
  if (!['home', 'instances', 'discover', 'mods', 'appearance', 'audio', 'console', 'settings'].includes(page)) return;
  activePage = page;
  document.querySelectorAll('.nav-item').forEach((item) => item.classList.toggle('active', item.dataset.page === page));
  document.querySelectorAll('.profile-chip, .brand-lockup').forEach((item) => item.classList.toggle('active', item.dataset.page === page));
  const crumb = document.querySelector('.topbar-left');
  if (crumb) crumb.innerHTML = topbarTitle();
  renderPage();
}

function pageHeading(eyebrow, title, description, action = '') {
  return `<div class="page-heading"><div><div class="eyebrow">${eyebrow}</div><h1>${title}</h1><p>${description}</p></div>${action}</div>`;
}

function instanceCard(instance, compact = false) {
  const selected = instance.id === selectedInstanceId;
  const status = installationStatuses[instance.id];
  const supported = ['Vanilla', 'Fabric', 'Forge', 'NeoForge', 'Quilt'].includes(instance.loader);
  const ready = Boolean(status?.installed);
  const statusLabel = status ? (ready ? 'READY' : 'NOT READY') : 'CHECKING';
  const statusTone = ready ? 'is-ready' : status ? 'is-missing' : '';
  const statusTitle = status?.error || (ready ? 'Game files, libraries, assets and Java runtime are present.' : `${status?.missingFiles ?? 'Some'} required files are missing. Install or repair the official game files before launching.`);
  return `<article class="instance-card ${selected ? 'selected' : ''} ${compact ? 'compact' : ''}" data-instance="${escapeHtml(instance.id)}">
    <div class="instance-art art-${loaderClass(instance.loader)}">
      <div class="art-grid"></div><span class="art-version">${escapeHtml(instance.minecraftVersion)}</span>
      <div class="art-cube"><i></i><i></i><i></i><i></i><i></i><i></i></div>
      <span class="art-loader">${escapeHtml(instance.loader)}</span>
    </div>
    <div class="instance-card-content">
      <div class="instance-name-row"><h3>${escapeHtml(instance.name)}</h3><span class="instance-status ${statusTone}" title="${escapeHtml(statusTitle)}">${escapeHtml(statusLabel)}</span></div>
      <div class="instance-subline">Minecraft ${escapeHtml(instance.minecraftVersion)} <span>·</span> ${escapeHtml(instance.loader)}</div>
      <div class="instance-card-actions">
        <button class="button button-primary button-small" data-action="launch" data-id="${escapeHtml(instance.id)}" ${status && !ready ? 'disabled title="Install or repair the game files before launching."' : ''}>${icons.play}<span>Launch</span></button>
        <button class="button button-outline button-small" data-action="install-game" data-id="${escapeHtml(instance.id)}" ${!supported ? 'disabled title="Unsupported loader profile."' : ''}>${ready ? 'Repair' : 'Install / Repair'}</button>
        <button class="icon-button" title="Open instance folder" data-action="folder" data-id="${escapeHtml(instance.id)}">${icons.folder}</button>
        <button class="icon-button" title="Manage mods" data-action="manage" data-id="${escapeHtml(instance.id)}">${icons.mods}</button>
      </div>
    </div>
  </article>`;
}

function renderHome() {
  const instance = selectedInstance();
  const readyHero = instance ? `
    <div class="hero-copy">
      <div class="eyebrow hero-eyebrow"><span class="eyebrow-line"></span> YOUR WORKSPACE</div>
      <h1>Make room<br/>for <em>the next world.</em></h1>
      <p>Your Minecraft setups, content and tools. Kept in one considered place.</p>
      <div class="hero-actions"><button class="button button-primary" data-action="launch" data-id="${escapeHtml(instance.id)}" ${installationStatuses[instance.id] && !installationStatuses[instance.id].installed ? 'disabled title="Install or repair the game files before launching."' : ''}>${icons.play} Launch ${escapeHtml(instance.name)}</button><button class="button button-quiet" data-page="instances">View library ${icons.arrow}</button></div>
      <div class="hero-footnote"><span class="status-dot"></span> LAST SELECTED <b>${escapeHtml(instance.minecraftVersion)} / ${escapeHtml(instance.loader)}</b></div>
    </div>` : `
    <div class="hero-copy">
      <div class="eyebrow hero-eyebrow"><span class="eyebrow-line"></span> YOUR WORKSPACE</div>
      <h1>Make room<br/>for <em>the next world.</em></h1>
      <p>A considered home for Minecraft versions, game files and your own setup.</p>
      <div class="hero-actions"><button class="button button-primary" data-action="create-instance">${icons.plus} Create your first instance</button><button class="button button-quiet" data-page="discover">Explore content ${icons.arrow}</button></div>
      <div class="hero-footnote"><span class="status-dot"></span> LOCAL PROFILE <b>${escapeHtml(state.localProfile?.username || 'Player')}</b></div>
    </div>`;
  return `
    ${pageHeading(new Date().toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' }).toUpperCase(), 'Good evening.', 'A focused space for your Minecraft setup.', '<span class="heading-meta">SLICKLAUNCHER <b>0.6.0</b></span>')}
    <section class="hero-panel">
      <div class="hero-grain"></div>
      ${readyHero}
      <div class="hero-mark-wrap"><img src="/assets-logo.png" alt="" class="hero-mark"/><div class="hero-mark-label">S / L&nbsp;&nbsp; SYSTEM MARK</div></div>
      <div class="hero-index">01 <span>/</span> 04</div>
    </section>
    <div class="metric-row">
      <div class="metric-card"><span class="metric-label">INSTANCES</span><div class="metric-value">${String(state.instances.length).padStart(2, '0')}<small> profiles</small></div><div class="metric-foot">Stored locally on this device</div></div>
      <div class="metric-card"><span class="metric-label">CONTENT FILES</span><div class="metric-value">${String(currentMods.length).padStart(2, '0')}<small> files</small></div><div class="metric-foot">Mods, shaders and resource packs</div></div>
      <div class="metric-card"><span class="metric-label">MEMORY ALLOCATION</span><div class="metric-value">${state.preferences?.ramGb || 4}<small> GB</small></div><div class="metric-foot">Configured launcher preference</div></div>
      <div class="metric-card metric-card-status"><span class="metric-label">APP STATUS</span><div class="metric-value metric-status"><i></i> Ready</div><div class="metric-foot">Native Rust workspace</div></div>
    </div>
    <div class="section-heading"><div><div class="eyebrow">YOUR LIBRARY</div><h2>Instances</h2></div><button class="text-action" data-page="instances">All instances ${icons.arrow}</button></div>
    ${state.instances.length ? `<div class="instance-grid">${state.instances.slice(0, 3).map((item) => instanceCard(item, true)).join('')}</div>` : `
      <div class="empty-library"><div class="empty-mark">${icons.instances}</div><div><h3>Your library starts here.</h3><p>Create an instance profile to organise your game version, loader and installed content.</p></div><button class="button button-outline" data-action="create-instance">${icons.plus} New instance</button></div>`}
    <div class="lower-grid">
      <section class="sub-panel now-playing-panel"><div class="panel-topline"><span class="eyebrow">LISTENING SPACE</span><span class="small-status">NOT CONNECTED</span></div><div class="spotify-row"><div class="spotify-art">${icons.music}</div><div class="spotify-copy"><strong>Spotify connection</strong><span>Track metadata can be connected with your own Spotify app credentials.</span></div><button class="icon-button" data-page="audio">${icons.arrow}</button></div><div class="mini-wave"><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i></div></section>
      <section class="sub-panel quick-panel"><div class="panel-topline"><span class="eyebrow">QUICK ACCESS</span><span class="panel-index">02 / 02</span></div><button class="quick-link" data-page="discover"><span class="quick-icon">${icons.discover}</span><span><b>Browse Modrinth</b><small>Mods, shaders and resource packs</small></span>${icons.arrow}</button><button class="quick-link" data-page="appearance"><span class="quick-icon">${icons.avatar}</span><span><b>Avatar studio</b><small>Preview a public Minecraft skin</small></span>${icons.arrow}</button></section>
    </div>`;
}

function renderInstances() {
  return `${pageHeading('LIBRARY / 01', 'Instances', 'Keep each game version, mod loader and its content in an isolated workspace.', `<button class="button button-primary" data-action="create-instance">${icons.plus} New instance</button>`)}
    ${state.instances.length ? `<div class="library-toolbar"><span>${state.instances.length} LOCAL PROFILE${state.instances.length === 1 ? '' : 'S'}</span><span class="toolbar-note">Profiles and folders are stored on this device.</span></div><div class="instance-grid instance-grid-large">${state.instances.map((item) => instanceCard(item)).join('')}</div>` : `<div class="empty-state"><div class="empty-mark large">${icons.instances}</div><div class="eyebrow">A CLEAN START</div><h2>No instances yet.</h2><p>Create a profile for Vanilla, Fabric, Forge, NeoForge or Quilt. Game installation and Microsoft sign-in are separate steps.</p><button class="button button-primary" data-action="create-instance">${icons.plus} Create instance</button></div>`}`;
}

function renderDiscover() {
  const instance = selectedInstance();
  const currentVersion = instance?.minecraftVersion || '1.21.4';
  const currentLoader = instance && instance.loader !== 'Vanilla' ? loaderClass(instance.loader) : 'all';
  const versionOptions = [...new Set([currentVersion, '1.21.4', '1.21.1', '1.20.1', '1.19.2', 'all'])];
  return `${pageHeading('MARKETPLACE / 02', 'Discover', 'Browse Modrinth mods, shaders and resource packs. Install compatible content directly into an isolated instance.', '<span class="provider-pill"><span class="provider-dot"></span> MODRINTH API</span>')}
    <section class="discover-search-panel">
      <div class="search-main">${icons.search}<input id="modSearch" type="search" placeholder="Search mods, shaders or resource packs..." autocomplete="off"/><button id="runSearch" class="button button-primary">Search ${icons.arrow}</button></div>
      <div class="filter-row"><label>TYPE<select id="projectType"><option value="mod">Mods</option><option value="shader">Shaders</option><option value="resourcepack">Resource packs</option><option value="modpack">Modpacks</option></select></label><label>LOADER<select id="loaderFilter"><option value="fabric" ${currentLoader === 'fabric' ? 'selected' : ''}>Fabric</option><option value="forge" ${currentLoader === 'forge' ? 'selected' : ''}>Forge</option><option value="neoforge" ${currentLoader === 'neoforge' ? 'selected' : ''}>NeoForge</option><option value="quilt" ${currentLoader === 'quilt' ? 'selected' : ''}>Quilt</option><option value="all" ${currentLoader === 'all' ? 'selected' : ''}>All loaders</option></select></label><label>GAME VERSION<select id="versionFilter">${versionOptions.map((version) => `<option value="${escapeHtml(version)}" ${version === currentVersion ? 'selected' : ''}>${escapeHtml(version === 'all' ? 'All versions' : version)}</option>`).join('')}</select></label><label>INSTALL TO<select id="targetInstance">${state.instances.length ? state.instances.map((item) => `<option value="${escapeHtml(item.id)}" ${item.id === selectedInstanceId ? 'selected' : ''}>${escapeHtml(item.name)}</option>`).join('') : '<option value="">Create an instance first</option>'}</select></label></div>
      <p class="catalogue-note">For mods, the game version and loader filters must match the selected instance. Required dependencies install automatically. Modpacks require their compatible loader to be installed first.</p>
    </section>
    <div class="result-toolbar"><div><div class="eyebrow">PROJECT CATALOGUE</div><h2 id="resultTitle">Popular community projects</h2></div><span id="resultCount" class="result-count">WAITING FOR SEARCH</span></div>
    <div id="projectResults" class="project-grid"><div class="search-empty"><div class="empty-mark">${icons.discover}</div><h3>Find something useful.</h3><p>Search compatible mods, shaders and resource packs from Modrinth.</p></div></div>`;
}
function renderMods() {
  const instance = selectedInstance();
  return `${pageHeading('INSTANCE TOOLS / 03', 'Content manager', 'Manage installed mods for the selected Fabric, Forge, NeoForge or Quilt instance.', `<button class="button button-outline" data-page="discover">${icons.plus} Browse content</button>`)}
    ${instance ? `<div class="selected-instance-bar"><div class="instance-mini-mark">${icons.instances}</div><div><span class="eyebrow">SELECTED INSTANCE</span><strong>${escapeHtml(instance.name)}</strong><small>Minecraft ${escapeHtml(instance.minecraftVersion)} · ${escapeHtml(instance.loader)}</small></div><button class="button button-quiet" data-page="instances">Change instance ${icons.arrow}</button></div><div class="mods-toolbar"><div><h2>Installed content</h2><p>Enable or disable mods, shader packs and resource packs without deleting their files.</p></div><button class="button button-outline button-small" data-action="refresh-mods">Refresh list</button></div><div id="modsList" class="mods-list"><div class="loading-row">Reading the local mods folder…</div></div>` : `<div class="empty-state"><div class="empty-mark large">${icons.mods}</div><div class="eyebrow">NO INSTANCE SELECTED</div><h2>Create a profile first.</h2><p>Each instance gets its own mods, resource packs, shader packs, worlds and screenshots folders.</p><button class="button button-primary" data-action="create-instance">${icons.plus} Create instance</button></div>`}`;
}

function renderAppearance() {
  const mode = state.localProfile?.profileMode === 'online' ? 'online' : 'offline';
  const lookupName = state.localProfile?.skinLookup || state.localProfile?.username || 'Player';
  return `${pageHeading('PERSONAL / 04', 'Avatar studio', 'A clean 2D pixel portrait, resolved from the selected Minecraft profile.', '<span class="provider-pill">SKIN LOOKUP</span>')}
    <div class="avatar-layout"><section class="avatar-stage"><div class="stage-topline"><span class="eyebrow">PIXEL AVATAR / 2D</span><span id="skinModelBadge" class="small-status">AWAITING PROFILE</span></div><div class="skin-portrait-frame"><div id="skinPortrait" class="skin-portrait" role="img" aria-label="Minecraft pixel avatar"><span class="portrait-placeholder">SL</span></div></div><div class="stage-caption"><span>PIXEL-PERFECT SKIN PORTRAIT</span><span>64 × 64 TEXTURE</span></div></section>
      <section class="avatar-controls"><div class="eyebrow">PROFILE SETTINGS</div><h2>Your name.<br/>Your avatar.</h2><p>Use an online Minecraft username to retrieve its public Mojang skin. Offline profiles use the same public lookup when available, then fall back to a locally generated avatar. No account sign-in is required.</p>
        <form id="localProfileForm" class="local-profile-form"><label for="localDisplayName">LOCAL DISPLAY NAME</label><div class="input-with-button"><input id="localDisplayName" maxlength="16" value="${escapeHtml(state.localProfile?.username || 'Player')}" autocomplete="off"/><button class="button button-outline" type="submit" id="saveLocalProfile">Save name</button></div></form>
        <div class="mode-label">PROFILE MODE</div><div class="profile-mode-switch" role="radiogroup" aria-label="Profile mode"><label class="mode-option"><input type="radio" name="profileMode" value="offline" ${mode === 'offline' ? 'checked' : ''}/><span>Offline profile</span></label><label class="mode-option"><input type="radio" name="profileMode" value="online" ${mode === 'online' ? 'checked' : ''}/><span>Online username</span></label></div>
        <form id="skinForm" class="skin-form"><label for="skinUsername">MINECRAFT USERNAME</label><div class="input-with-button"><input id="skinUsername" name="skinUsername" maxlength="16" value="${escapeHtml(lookupName)}" placeholder="Enter a Minecraft username" autocomplete="off"/><button class="button button-primary" type="submit" id="skinLookupButton">Find avatar ${icons.arrow}</button></div></form>
        <div class="profile-note"><span>${icons.shield}</span><div><strong>Public profile only</strong><p>Online lookup uses Mojang's public profile and texture services. Offline names are kept locally; names without a public Mojang profile receive a local fallback portrait. No credentials or tokens are collected.</p></div></div>
        <div id="skinDetails" class="skin-details"><span class="detail-label">PROFILE</span><strong>Ready to look up</strong><span>Avatar will be matched to the selected username.</span></div></section></div>`;
}

function renderAudio() {
  return `${pageHeading('STUDIO / 05', 'Audio lab', 'A restrained control surface for the launcher’s audio experiments.', '<span class="provider-pill">PREVIEW MODE</span>')}
    <div class="audio-layout"><section class="sub-panel spotify-card"><div class="panel-topline"><span class="eyebrow">SPOTIFY CONNECT</span><span class="small-status">NOT CONFIGURED</span></div><div class="spotify-large-art">${icons.music}</div><h2>Soundtrack<br/>to your session.</h2><p>Spotify track metadata can be added with an OAuth app registration. Spotify’s public Web API does not provide a general lyrics endpoint, so synced lyrics need a separate licensed lyrics source.</p><div class="integration-row"><span class="integration-dot"></span><div><strong>Currently playing</strong><small>Awaiting Spotify authorization</small></div></div><div class="integration-row"><span class="integration-dot muted"></span><div><strong>Lyrics panel</strong><small>Provider integration required</small></div></div></section>
      <section class="sub-panel audio-console"><div class="panel-topline"><span class="eyebrow">SPATIAL AUDIO TEST</span><span class="small-status">LOCAL PREVIEW</span></div><h2>Sound, in<br/>three dimensions.</h2><p>Test stereo panning and gain using a locally generated tone. These controls do not boost Windows or system-wide audio.</p><div class="audio-orbit"><div class="orbit-ring ring-one"></div><div class="orbit-ring ring-two"></div><div class="orbit-center"></div><span class="orbit-point point-left">L</span><span class="orbit-point point-right">R</span></div><div class="audio-control"><label for="previewGain">PREVIEW GAIN <b id="gainValue">80%</b></label><input id="previewGain" type="range" min="10" max="160" value="80"/><div class="range-hints"><span>QUIET</span><span>BOOSTED PREVIEW</span></div></div><div class="audio-control"><label for="stereoPan">STEREO POSITION <b id="panValue">CENTER</b></label><input id="stereoPan" type="range" min="-100" max="100" value="0"/><div class="range-hints"><span>LEFT</span><span>RIGHT</span></div></div><button id="testTone" class="button button-primary full-button">${icons.play} Play test tone</button><div class="fine-print">Preview controls only affect this test tone. System-wide audio processing is not included.</div></section></div>`;
}

function renderConsole() {
  const logs = eventLog.length ? eventLog : [{ time: new Date().toLocaleTimeString([], { hour12: false }), type: 'INFO', message: 'SlickLauncher interface initialized.' }, { time: new Date().toLocaleTimeString([], { hour12: false }), type: 'INFO', message: isTauri ? 'Native Rust bridge detected.' : 'Browser preview mode; native commands are unavailable.' }];
  return `${pageHeading('DIAGNOSTICS / 06', 'Console', 'A local event stream for launcher actions and integration status.', '<button class="button button-outline" id="copyLogs">Copy log</button>')}
    <section class="console-panel"><div class="console-toolbar"><div><span class="console-live-dot"></span> LOCAL EVENT STREAM</div><span>SESSION / ${new Date().toISOString().slice(0, 10)}</span></div><div class="console-output" id="consoleOutput">${logs.map((entry) => `<div class="log-line"><span class="log-time">${escapeHtml(entry.time)}</span><span class="log-type type-${entry.type.toLowerCase()}">${escapeHtml(entry.type)}</span><span class="log-message">${escapeHtml(entry.message)}</span></div>`).join('')}</div><div class="console-foot"><span>LOGS ARE STORED IN MEMORY FOR THIS SESSION</span><span>${logs.length} ENTRIES</span></div></section>`;
}

function renderSettings() {
  const clientId = localStorage.getItem('slicklauncher.microsoftClientId') || '';
  const accountBlock = minecraftAccount
    ? `<div class="security-card"><div class="security-icon">${icons.shield}</div><div><strong>${escapeHtml(minecraftAccount.username)}</strong><p>Microsoft account verified with Minecraft Java Edition entitlement. The game token stays in memory for this app session. After sign-in, installed single-player profiles can still be started if the network connection drops. Online services still require a connection.</p></div><span class="small-status">CONNECTED</span></div><button class="button button-outline" id="signOutMinecraft" type="button">Sign out</button>`
    : `<div class="security-card"><div class="security-icon">${icons.shield}</div><div><strong>No Minecraft account connected</strong><p>Use a Microsoft account that owns Minecraft: Java Edition. SlickLauncher verifies Xbox access and the Java Edition entitlement before game launch.</p></div><span class="small-status">NOT CONNECTED</span></div>
      <label class="auth-client-label" for="microsoftClientId">MICROSOFT ENTRA CLIENT ID</label><input id="microsoftClientId" class="auth-client-input" value="${escapeHtml(clientId)}" placeholder="Application (client) ID" autocomplete="off" spellcheck="false"/><button class="button button-primary" id="signInMinecraft" type="button">Sign in with Microsoft ${icons.arrow}</button>
      <p class="auth-help">SlickLauncher needs its own public-client app registration. Create an app in Microsoft Entra, enable public client/device-code flow, allow personal Microsoft accounts, then paste its Application (client) ID here. The ID is not a password. Do not paste a client secret.</p>`;
  return `${pageHeading('SYSTEM / 07', 'Settings', 'Configure local preferences and connect an eligible Minecraft account.', '')}
    <div class="settings-layout"><section class="settings-section"><div class="settings-title"><div class="eyebrow">PERFORMANCE</div><h2>Memory allocation</h2><p>Maximum Java heap memory for Minecraft. Leave memory for Windows and other applications.</p></div><div class="setting-card"><label for="ramAllocation">ALLOCATED MEMORY <b id="ramValue">${state.preferences?.ramGb || 4} GB</b></label><input id="ramAllocation" type="range" min="2" max="16" step="1" value="${state.preferences?.ramGb || 4}"/><div class="range-hints"><span>2 GB</span><span>16 GB</span></div></div><div class="setting-card setting-toggle"><div><strong>Reduce motion</strong><span>Use fewer interface transitions.</span></div><input id="reduceMotion" type="checkbox" ${state.preferences?.reduceMotion ? 'checked' : ''}/></div><div class="setting-card setting-toggle"><div><strong>Compact layout</strong><span>Reduce spacing in lists and cards.</span></div><input id="compactMode" type="checkbox" ${state.preferences?.compactMode ? 'checked' : ''}/></div></section>
      <section class="settings-section"><div class="settings-title"><div class="eyebrow">ACCOUNT & SECURITY</div><h2>Minecraft account</h2><p>Device-code sign-in. Your Microsoft password is entered only on Microsoft's own website.</p></div><div class="auth-account-panel">${accountBlock}<div id="authStatus" class="auth-status" aria-live="polite"></div></div><div class="security-card"><div class="security-icon">${icons.folder}</div><div><strong>Local game files</strong><p>Minecraft versions, libraries, assets and Java runtimes are stored under SlickLauncher's application data folder. Game access tokens are not saved to disk.</p></div><span class="small-status">ON DEVICE</span></div></section></div>
    <div class="about-strip"><img src="/assets-logo.png" alt=""/><div><strong>SlickLauncher</strong><span>Rust + Tauri 2 · Build 0.6.0 · Graphite glass edition</span></div><span class="about-license">EARLY ACCESS / SOURCE AVAILABLE</span></div>`;
}

function renderPage() {
  const content = document.querySelector('#pageContent');
  if (!content) return;
  const renderers = { home: renderHome, instances: renderInstances, discover: renderDiscover, mods: renderMods, appearance: renderAppearance, audio: renderAudio, console: renderConsole, settings: renderSettings };
  content.innerHTML = (renderers[activePage] || renderHome)();
  bindPageEvents();
  if (activePage === 'mods') refreshMods();
  if (activePage === 'appearance') setupAvatarPreview();
  if (activePage === 'console') bindConsole();
  if (activePage === 'settings') bindSettings();
  if (activePage === 'audio') bindAudio();
}

function bindPageEvents() {
  document.querySelectorAll('#pageContent [data-page]').forEach((button) => button.addEventListener('click', () => navigate(button.dataset.page)));
  document.querySelectorAll('#pageContent [data-action]').forEach((button) => button.addEventListener('click', async () => {
    const action = button.dataset.action;
    if (action === 'create-instance') openCreateModal();
    if (action === 'launch') {
      button.disabled = true;
      try {
        const message = await call('launch_minecraft_instance', { instanceId: button.dataset.id, ramGb: Number(state.preferences?.ramGb || 4) });
        logEvent(message, 'INFO');
        toast('Minecraft is starting.', 'success');
      } catch (error) { toast(String(error), 'error'); logEvent(`Launch failed: ${String(error)}`, 'ERROR'); await refreshInstallationStatus(button.dataset.id); renderPage(); }
      finally { button.disabled = false; }
    }
    if (action === 'install-game') {
      const instance = state.instances.find((item) => item.id === button.dataset.id);
      if (!instance) return;
      button.disabled = true;
      const previous = button.textContent;
      button.textContent = 'Installing…';
      try {
        const result = await call('download_minecraft_instance', { instanceId: instance.id });
        logEvent(`Installed Minecraft ${result.version}; Java ${result.runtimeMajor}; ${result.filesChecked} game files checked.`, 'INFO');
        toast(`Minecraft ${result.version} is installed and verified.`, 'success');
        await refreshInstallationStatus(instance.id);
        renderPage();
      } catch (error) {
        logEvent(`Minecraft install failed: ${String(error)}`, 'ERROR');
        toast(String(error), 'error');
        hideMinecraftProgress();
      } finally {
        button.disabled = false;
        button.textContent = previous;
      }
    }
    if (action === 'folder') {
      try { await call('open_instance_folder', { instanceId: button.dataset.id }); toast('Instance folder opened.', 'success'); }
      catch (error) { toast(String(error), 'error'); }
    }
    if (action === 'manage') { selectedInstanceId = button.dataset.id; navigate('mods'); }
    if (action === 'refresh-mods') refreshMods();
  }));
  document.querySelectorAll('.instance-card').forEach((card) => card.addEventListener('click', (event) => {
    if (event.target.closest('button')) return;
    selectedInstanceId = card.dataset.instance;
    renderPage();
    void refreshInstallationStatus(selectedInstanceId).then(() => renderPage());
  }));
  const create = document.querySelector('#createInstanceInline');
  create?.addEventListener('click', openCreateModal);
  const search = document.querySelector('#runSearch');
  search?.addEventListener('click', runModrinthSearch);
  document.querySelector('#modSearch')?.addEventListener('keydown', (event) => { if (event.key === 'Enter') runModrinthSearch(); });
  document.querySelector('#targetInstance')?.addEventListener('change', (event) => {
    const instance = state.instances.find((item) => item.id === event.target.value);
    if (!instance) return;
    selectedInstanceId = instance.id;
    const version = document.querySelector('#versionFilter');
    const loader = document.querySelector('#loaderFilter');
    if (version && [...version.options].some((option) => option.value === instance.minecraftVersion)) version.value = instance.minecraftVersion;
    if (loader) loader.value = instance.loader === 'Vanilla' ? 'all' : loaderClass(instance.loader);
  });
  document.querySelector('#skinForm')?.addEventListener('submit', runSkinLookup);
  document.querySelectorAll('input[name="profileMode"]').forEach((input) => input.addEventListener('change', () => { state.localProfile.profileMode = input.value; }));
  document.querySelector('#localProfileForm')?.addEventListener('submit', saveLocalProfile);
}

function openCreateModal() {
  const root = document.querySelector('#modalRoot');
  modalOpen = true;
  root.innerHTML = `<div class="modal-backdrop" id="modalBackdrop"><section class="modal-card" role="dialog" aria-modal="true" aria-labelledby="modalTitle"><div class="modal-top"><span class="eyebrow">NEW WORKSPACE</span><button class="icon-button" id="modalClose" aria-label="Close">${icons.close}</button></div><h2 id="modalTitle">Create an instance.</h2><p>Prepare a separate folder structure for this Minecraft setup.</p><form id="createInstanceForm"><label>INSTANCE NAME<input name="name" maxlength="48" required value="My Minecraft setup"/></label><div class="modal-form-row"><label>MINECRAFT VERSION<select name="minecraftVersion" id="minecraftVersionSelect" required><option value="1.21.4">Loading official versions…</option></select></label><label>LOADER<select name="loader"><option>Vanilla</option><option>Fabric</option><option>Forge</option><option>NeoForge</option><option>Quilt</option></select></label></div><div class="modal-note">SlickLauncher installs Vanilla, Fabric, Forge, NeoForge and Quilt profiles. Modded instances require compatible mods and dependencies. Launching requires a valid Minecraft Java account.</div><div class="modal-actions"><button type="button" class="button button-quiet" id="modalCancel">Cancel</button><button type="submit" class="button button-primary" id="createSubmit">Create profile ${icons.arrow}</button></div></form></section></div>`;
  document.querySelector('#modalClose')?.addEventListener('click', closeModal);
  document.querySelector('#modalCancel')?.addEventListener('click', closeModal);
  document.querySelector('#modalBackdrop')?.addEventListener('click', (event) => { if (event.target.id === 'modalBackdrop') closeModal(); });
  document.querySelector('#createInstanceForm')?.addEventListener('submit', createInstance);
  document.querySelector('input[name="name"]')?.focus();
  loadMinecraftVersionOptions();
}

function closeModal() {
  modalOpen = false;
  const root = document.querySelector('#modalRoot');
  if (root) root.innerHTML = '';
}

async function createInstance(event) {
  event.preventDefault();
  const form = new FormData(event.currentTarget);
  const args = {
    name: String(form.get('name') || '').trim(),
    minecraftVersion: String(form.get('minecraftVersion') || '').trim(),
    loader: String(form.get('loader') || 'Vanilla'),
  };
  const submit = document.querySelector('#createSubmit');
  submit.disabled = true;
  submit.textContent = 'Creating…';
  try {
    if (isTauri) state = await call('create_instance', args);
    else {
      const id = `preview-${Date.now()}`;
      state.instances.unshift({ id, name: args.name, minecraftVersion: args.minecraftVersion, loader: args.loader, createdAt: Date.now(), path: 'Browser preview only' });
    }
    selectedInstanceId = state.instances[0]?.id || null;
    logEvent(`Created instance profile: ${args.name}`, 'INFO');
    closeModal();
    shell();
    await refreshInstallationStatus(selectedInstanceId);
    renderPage();
    toast('Instance profile created.', 'success');
  } catch (error) {
    toast(String(error), 'error');
    submit.disabled = false;
    submit.innerHTML = `Create profile ${icons.arrow}`;
  }
}

async function runModrinthSearch() {
  const query = document.querySelector('#modSearch')?.value?.trim() || '';
  const projectType = document.querySelector('#projectType')?.value || 'mod';
  const loader = projectType === 'mod' ? (document.querySelector('#loaderFilter')?.value || 'fabric') : 'all';
  const minecraftVersion = document.querySelector('#versionFilter')?.value || '1.21.4';
  const results = document.querySelector('#projectResults');
  const count = document.querySelector('#resultCount');
  if (!results) return;
  results.innerHTML = '<div class="loading-panel"><span class="loading-spinner"></span> Querying Modrinth…</div>';
  count.textContent = 'SEARCHING';
  try {
    latestSearch = await call('modrinth_search', { query, projectType, loader, minecraftVersion });
    count.textContent = `${latestSearch.length} RESULTS`;
    document.querySelector('#resultTitle').textContent = query ? `Results for “${query}”` : 'Popular community projects';
    if (!latestSearch.length) {
      results.innerHTML = '<div class="search-empty"><div class="empty-mark">' + icons.search + '</div><h3>No matching projects.</h3><p>Try a different search or broaden the version and loader filters.</p></div>';
      return;
    }
    results.innerHTML = latestSearch.map(projectCard).join('');
    results.querySelectorAll('[data-install-project]').forEach((button) => button.addEventListener('click', () => installMod(button.dataset.installProject, button.dataset.projectType)));
  } catch (error) {
    count.textContent = 'UNAVAILABLE';
    results.innerHTML = `<div class="search-empty"><div class="empty-mark">${icons.discover}</div><h3>Could not load catalogue.</h3><p>${escapeHtml(String(error))}</p><small>Run this page inside the Tauri desktop app to use the Rust network bridge.</small></div>`;
  }
}

function projectCard(project) {
  const icon = project.iconUrl ? `<img src="${escapeHtml(project.iconUrl)}" alt="" loading="lazy"/>` : '<span class="project-placeholder">' + icons.mods + '</span>';
  const category = project.categories?.slice(0, 2).join(' · ') || project.projectType;
  const activeInstance = state.instances.find((item) => item.id === selectedInstanceId) || state.instances[0];
  const modTargetReady = Boolean(activeInstance && activeInstance.loader !== 'Vanilla');
  const installable = ['mod', 'shader', 'resourcepack', 'modpack'].includes(project.projectType) && (project.projectType !== 'mod' || modTargetReady) && Boolean(activeInstance);
  const action = installable
    ? `<button class="button button-outline button-small" data-install-project="${escapeHtml(project.projectId)}" data-project-type="${escapeHtml(project.projectType)}">${project.projectType === 'modpack' ? 'Import pack' : 'Install'} ${icons.arrow}</button>`
    : project.projectType === 'mod'
      ? '<button class="button button-outline button-small" disabled title="Select a Fabric, Forge, NeoForge or Quilt instance first">Choose mod loader</button>'
      : !activeInstance ? '<button class="button button-outline button-small" disabled title="Create an instance first">Create instance first</button>'
      : '<button class="button button-outline button-small" disabled title="This project type is not supported yet">Not supported</button>';
  return `<article class="project-card"><div class="project-card-top"><div class="project-icon">${icon}</div><span class="project-type">${escapeHtml(project.projectType || 'MOD')}</span></div><h3>${escapeHtml(project.title)}</h3><p>${escapeHtml(project.description)}</p><div class="project-meta"><span>${escapeHtml(project.author)}</span><span>${formatNumber(project.downloads)} downloads</span></div><div class="project-card-bottom"><span>${escapeHtml(category)}</span>${action}</div></article>`;
}

async function installMod(projectId, projectType = 'mod') {
  const instanceId = document.querySelector('#targetInstance')?.value || selectedInstanceId;
  const instance = state.instances.find((item) => item.id === instanceId);
  if (!instance) { toast('Create an instance before installing mods.', 'error'); return; }
  const button = document.querySelector(`[data-install-project="${CSS.escape(projectId)}"]`);
  if (button) { button.disabled = true; button.textContent = projectType === 'modpack' ? 'Importing…' : 'Installing…'; }
  const loader = loaderClass(instance.loader);
  if (projectType === 'mod' && loader === 'vanilla') { toast('Choose a Fabric, Forge, NeoForge or Quilt instance to install mods.', 'error'); if (button) { button.disabled = false; button.innerHTML = `Install ${icons.arrow}`; } return; }
  try {
    const selectedVersion = document.querySelector('#versionFilter')?.value || 'all';
    const minecraftVersion = selectedVersion === 'all' ? instance.minecraftVersion : selectedVersion;
    const file = projectType === 'modpack'
      ? await call('modrinth_install_modpack', { projectId, instanceId, minecraftVersion })
      : await call('modrinth_install', { projectId, projectType, instanceId, minecraftVersion, loader: projectType === 'mod' ? loader : '' });
    const destination = projectType === 'modpack' ? 'instance files' : projectType === 'mod' ? 'mods' : projectType === 'shader' ? 'shaderpacks' : 'resourcepacks';
    toast(`${file.displayName} installed to ${destination}.`, 'success');
    logEvent(`Installed ${file.fileName} into ${instance.name}${file.dependenciesInstalled ? ` with ${file.dependenciesInstalled} required dependencies` : ''}.`, 'INFO');
    if (activePage === 'mods') refreshMods();
    if (button) button.textContent = 'Installed';
  } catch (error) {
    toast(String(error), 'error');
    if (button) { button.disabled = false; button.innerHTML = `Install ${icons.arrow}`; }
  }
}

async function refreshMods() {
  const instance = selectedInstance();
  const list = document.querySelector('#modsList');
  if (!instance || !list) { currentMods = []; return; }
  if (!isTauri) {
    currentMods = [];
    list.innerHTML = '<div class="loading-row">Native filesystem access is available in the desktop app.</div>';
    return;
  }
  list.innerHTML = '<div class="loading-row"><span class="loading-spinner"></span> Reading local mod files…</div>';
  try {
    currentMods = await call('list_instance_content', { instanceId: instance.id });
    if (!currentMods.length) {
      list.innerHTML = `<div class="empty-list"><div class="empty-mark">${icons.mods}</div><strong>No installed content.</strong><span>Find compatible mods, shader packs and resource packs in Discover.</span><button class="button button-outline button-small" data-page="discover">Browse Modrinth ${icons.arrow}</button></div>`;
      list.querySelector('[data-page="discover"]')?.addEventListener('click', () => navigate('discover'));
      return;
    }
    list.innerHTML = `<div class="mods-list-head"><span>CONTENT FILE</span><span>SIZE</span><span>STATUS</span><span></span></div>${currentMods.map((mod) => `<div class="mod-row"><div class="mod-file-icon">${icons.mods}</div><div class="mod-file-name"><strong>${escapeHtml(mod.displayName)}</strong><small>${escapeHtml(mod.fileName)} <em>${escapeHtml(mod.category)}</em></small></div><span class="mod-size">${(mod.sizeBytes / 1024 / 1024).toFixed(1)} MB</span><span class="mod-status ${mod.enabled ? 'enabled' : 'disabled'}">${mod.enabled ? 'Enabled' : 'Disabled'}</span><label class="switch"><input type="checkbox" data-content-toggle="${escapeHtml(mod.fileName)}" data-content-category="${escapeHtml(mod.category)}" ${mod.enabled ? 'checked' : ''}/><span></span></label></div>`).join('')}`;
    list.querySelectorAll('[data-content-toggle]').forEach((input) => input.addEventListener('change', async () => {
      input.disabled = true;
      try {
        currentMods = await call('toggle_instance_content', { instanceId: instance.id, category: input.dataset.contentCategory, fileName: input.dataset.contentToggle, enabled: input.checked });
        logEvent(`${input.checked ? 'Enabled' : 'Disabled'} ${input.dataset.contentCategory} file ${input.dataset.contentToggle}.`, 'INFO');
        refreshMods();
      } catch (error) { toast(String(error), 'error'); input.checked = !input.checked; input.disabled = false; }
    }));
  } catch (error) {
    list.innerHTML = `<div class="loading-row">${escapeHtml(String(error))}</div>`;
  }
}

function selectedProfileMode() {
  return document.querySelector('input[name="profileMode"]:checked')?.value || state.localProfile?.profileMode || 'offline';
}

function paintFallbackAvatar(canvas, username) {
  const context = canvas.getContext('2d');
  context.imageSmoothingEnabled = false;
  const hash = [...String(username || 'Player')].reduce((value, character) => ((value * 31) + character.charCodeAt(0)) >>> 0, 7);
  const hair = ['#343337', '#51443d', '#77716b', '#29292d'][hash % 4];
  const skin = ['#cda98e', '#e0b99a', '#b98f75', '#d2ad91'][Math.floor(hash / 7) % 4];
  const eye = '#29282b';
  const mouth = '#805b52';
  const rows = [
    'HHHHHHHH',
    'HHHHHHHH',
    'HHSSSSHH',
    'HSSSSSSH',
    'SESSSESS',
    'SESSSESS',
    'HSSSSSSH',
    'SSSMSSSS',
  ];
  const colors = { H: hair, S: skin, E: eye, M: mouth };
  context.clearRect(0, 0, canvas.width, canvas.height);
  for (let y = 0; y < 8; y += 1) {
    for (let x = 0; x < 8; x += 1) {
      const color = colors[rows[y][x]];
      if (!color) continue;
      context.fillStyle = color;
      context.fillRect(x * 16, y * 16, 16, 16);
    }
  }
}

async function renderSkinPortrait(skin) {
  const root = document.querySelector('#skinPortrait');
  if (!root) return;
  const canvas = document.createElement('canvas');
  canvas.width = 128;
  canvas.height = 128;
  const drawFallback = () => paintFallbackAvatar(canvas, skin.username);
  if (skin.skinDataUrl) {
    const image = new Image();
    image.onload = () => {
      const context = canvas.getContext('2d');
      context.imageSmoothingEnabled = false;
      context.clearRect(0, 0, 128, 128);
      if (image.naturalWidth >= 64 && image.naturalHeight >= 32) {
        context.drawImage(image, 8, 8, 8, 8, 0, 0, 128, 128);
        if (image.naturalHeight >= 64) context.drawImage(image, 40, 8, 8, 8, 0, 0, 128, 128);
      } else {
        drawFallback();
      }
      root.replaceChildren(canvas);
      setSidebarPortrait(canvas.toDataURL('image/png'), skin.username);
    };
    image.onerror = () => {
      drawFallback();
      root.replaceChildren(canvas);
      setSidebarPortrait(canvas.toDataURL('image/png'), skin.username);
    };
    image.src = skin.skinDataUrl;
  } else {
    drawFallback();
    root.replaceChildren(canvas);
    setSidebarPortrait(canvas.toDataURL('image/png'), skin.username);
  }
}

function setSidebarPortrait(dataUrl, username) {
  activeSkinPreview = { ...(activeSkinPreview || {}), username, portraitDataUrl: dataUrl };
  const avatar = document.querySelector('#sidebarAvatar');
  if (avatar) avatar.innerHTML = `<img src="${dataUrl}" alt="${escapeHtml(username)} avatar"/>`;
}

async function lookupAndRenderAvatar(username, mode, button = null) {
  if (!username) throw new Error('Enter a Minecraft username first.');
  if (button) {
    button.disabled = true;
    button.textContent = 'Checking…';
  }
  try {
    let skin;
    if (isTauri) {
      skin = await call('lookup_skin', { username, profileMode: mode });
    } else if (mode === 'offline') {
      skin = { username, uuid: '', model: 'default', skinDataUrl: '', profileMode: mode, source: 'offline-default' };
    } else {
      throw new Error('Online skin lookup is available in the desktop app.');
    }
    await renderSkinPortrait(skin);
    const badge = document.querySelector('#skinModelBadge');
    const details = document.querySelector('#skinDetails');
    if (badge) badge.textContent = skin.source === 'mojang' ? 'PUBLIC SKIN' : 'LOCAL AVATAR';
    if (details) {
      const sourceText = skin.source === 'mojang'
        ? (mode === 'offline' ? 'A public Mojang skin was found and is shown for this local profile.' : 'Resolved from the public Mojang profile service.')
        : 'A public Mojang skin could not be retrieved. This offline-only name uses a local generated avatar.';
      details.innerHTML = `<span class="detail-label">${mode === 'offline' ? 'OFFLINE PROFILE' : 'ONLINE USERNAME'}</span><strong>${escapeHtml(skin.username)}</strong><span>${escapeHtml(sourceText)}</span>${skin.uuid ? `<span>UUID ${escapeHtml(skin.uuid)}</span>` : ''}`;
    }
    state.localProfile.skinLookup = skin.username;
    state.localProfile.profileMode = mode;
    activeSkinPreview = { ...skin, portraitDataUrl: activeSkinPreview?.portraitDataUrl || '' };
    if (isTauri) state = await call('set_local_profile', {
      username: state.localProfile.username || 'Player',
      skinLookup: skin.username,
      profileMode: mode,
    });
    logEvent(`${skin.source === 'mojang' ? 'Loaded public skin' : 'Generated local offline avatar'} for ${skin.username}.`, 'INFO');
    toast(skin.source === 'mojang' ? `Loaded ${skin.username}'s skin.` : `Created an offline avatar for ${skin.username}.`, 'success');
    return skin;
  } catch (error) {
    const details = document.querySelector('#skinDetails');
    if (details) details.innerHTML = `<span class="detail-label">LOOKUP FAILED</span><strong>Avatar unavailable</strong><span>${escapeHtml(String(error))}</span>`;
    throw error;
  } finally {
    if (button) {
      button.disabled = false;
      button.innerHTML = `Find avatar ${icons.arrow}`;
    }
  }
}

async function setupAvatarPreview() {
  const input = document.querySelector('#skinUsername');
  if (!input) return;
  const username = state.localProfile?.skinLookup || state.localProfile?.username || 'Player';
  input.value = username;
  const mode = state.localProfile?.profileMode === 'online' ? 'online' : 'offline';
  const selector = document.querySelector(`input[name="profileMode"][value="${mode}"]`);
  if (selector) selector.checked = true;
  if (activeSkinPreview?.username?.toLowerCase() === username.toLowerCase() && activeSkinPreview?.profileMode === mode) {
    await renderSkinPortrait(activeSkinPreview);
    const badge = document.querySelector('#skinModelBadge');
    if (badge) badge.textContent = activeSkinPreview.source === 'mojang' ? 'PUBLIC SKIN' : 'LOCAL AVATAR';
    return;
  }
  try { await lookupAndRenderAvatar(username, mode); }
  catch (error) { toast(String(error), 'error'); }
}

async function saveLocalProfile(event) {
  event.preventDefault();
  const username = document.querySelector('#localDisplayName')?.value?.trim() || '';
  const mode = selectedProfileMode();
  if (!/^[A-Za-z0-9_]{1,16}$/.test(username)) {
    toast('Use 1 to 16 letters, numbers or underscores for the local name.', 'error');
    return;
  }
  try {
    state.localProfile.username = username;
    state.localProfile.profileMode = mode;
    state.localProfile.skinLookup = username;
    if (isTauri) state = await call('set_local_profile', { username, skinLookup: username, profileMode: mode });
    const name = document.querySelector('.profile-meta strong');
    if (name) name.textContent = username;
    const input = document.querySelector('#skinUsername');
    if (input) input.value = username;
    logEvent(`Saved local profile identity: ${username} (${mode}).`, 'INFO');
    toast('Local profile saved.', 'success');
    await lookupAndRenderAvatar(username, mode, document.querySelector('#skinLookupButton'));
  } catch (error) { toast(String(error), 'error'); }
}

async function runSkinLookup(event) {
  event?.preventDefault();
  const username = document.querySelector('#skinUsername')?.value?.trim() || '';
  const mode = selectedProfileMode();
  try {
    await lookupAndRenderAvatar(username, mode, document.querySelector('#skinLookupButton'));
  } catch (error) {
    toast(String(error), 'error');
  }
}

function bindConsole() {
  document.querySelector('#copyLogs')?.addEventListener('click', async () => {
    const text = eventLog.map((entry) => `${entry.time} [${entry.type}] ${entry.message}`).join('\n') || 'SlickLauncher initialized.';
    try { await navigator.clipboard.writeText(text); toast('Session log copied.', 'success'); }
    catch { toast('Clipboard access is unavailable.', 'error'); }
  });
}

function bindSettings() {
  const ram = document.querySelector('#ramAllocation');
  const ramValue = document.querySelector('#ramValue');
  ram?.addEventListener('input', () => { ramValue.textContent = `${ram.value} GB`; });
  const save = async () => {
    const preferences = {
      ramGb: Number(ram?.value || 4),
      reduceMotion: Boolean(document.querySelector('#reduceMotion')?.checked),
      compactMode: Boolean(document.querySelector('#compactMode')?.checked),
    };
    try {
      if (isTauri) state = await call('save_preferences', { preferences });
      document.body.classList.toggle('reduce-motion', preferences.reduceMotion);
      document.body.classList.toggle('compact-mode', preferences.compactMode);
      logEvent('Updated local interface preferences.', 'INFO');
    } catch (error) { toast(String(error), 'error'); }
  };
  ram?.addEventListener('change', save);
  document.querySelector('#reduceMotion')?.addEventListener('change', save);
  document.querySelector('#compactMode')?.addEventListener('change', save);
  document.querySelector('#signInMinecraft')?.addEventListener('click', startMicrosoftSignIn);
  document.querySelector('#signOutMinecraft')?.addEventListener('click', signOutMinecraft);
}

async function refreshInstallationStatus(instanceId) {
  const instance = state.instances.find((item) => item.id === instanceId);
  if (!instance) return;
  try {
    installationStatuses[instanceId] = await call('get_installation_status', { instanceId });
  } catch (error) {
    installationStatuses[instanceId] = { installed: false, missingFiles: 0, error: String(error) };
  }
}

async function refreshInstallationStatuses() {
  if (!isTauri || !state.instances.length) {
    installationStatuses = Object.create(null);
    if (activePage) renderPage();
    return;
  }
  // Avoid stat'ing every asset for every profile during startup. Check the selected
  // profile plus the two most recent profiles; other profiles are checked on selection.
  const targets = [...new Set([selectedInstanceId, ...state.instances.slice(0, 2).map((item) => item.id)].filter(Boolean))];
  await Promise.all(targets.map((id) => refreshInstallationStatus(id)));
  renderPage();
}

async function loadMinecraftVersionOptions() {
  const select = document.querySelector('#minecraftVersionSelect');
  if (!select || !isTauri) return;
  try {
    const versions = await call('get_minecraft_versions');
    const releases = versions.filter((version) => version.versionType === 'release');
    const snapshots = versions.filter((version) => version.versionType === 'snapshot');
    const latest = releases[0]?.id || versions[0]?.id || '1.21.4';
    const option = (version) => `<option value="${escapeHtml(version.id)}">${escapeHtml(version.id)} · ${escapeHtml(version.versionType)}</option>`;
    select.innerHTML = `<optgroup label="Latest releases">${releases.map(option).join('')}</optgroup>${snapshots.length ? `<optgroup label="Snapshots">${snapshots.map(option).join('')}</optgroup>` : ''}`;
    select.value = latest;
  } catch (error) {
    select.innerHTML = '<option value="1.21.4">1.21.4 · fallback</option>';
    toast(`Could not load Mojang version list: ${String(error)}`, 'error');
  }
}

async function startMicrosoftSignIn() {
  if (authPolling) return;
  const clientId = document.querySelector('#microsoftClientId')?.value?.trim() || '';
  const status = document.querySelector('#authStatus');
  if (clientId.length < 8) { toast('Enter the Microsoft Entra Application (client) ID first.', 'error'); return; }
  localStorage.setItem('slicklauncher.microsoftClientId', clientId);
  const button = document.querySelector('#signInMinecraft');
  if (button) { button.disabled = true; button.textContent = 'Starting sign-in…'; }
  try {
    const device = await call('begin_microsoft_sign_in', { clientId });
    await call('open_microsoft_verification_page');
    modalOpen = true;
    document.querySelector('#modalRoot').innerHTML = `<div class="modal-backdrop" id="authBackdrop"><section class="modal-card auth-device-modal" role="dialog" aria-modal="true" aria-labelledby="authDeviceTitle"><div class="modal-top"><span class="eyebrow">MICROSOFT DEVICE SIGN-IN</span><button class="icon-button" id="authDeviceClose" aria-label="Close">${icons.close}</button></div><h2 id="authDeviceTitle">Confirm this device.</h2><p>Microsoft's verification page has opened. Enter this one-time code there, then approve SlickLauncher.</p><div class="device-code" id="deviceCode">${escapeHtml(device.userCode)}</div><button class="button button-outline full-button" id="copyDeviceCode" type="button">Copy verification code</button><div class="auth-waiting" id="authWaiting">Waiting for Microsoft approval…</div><div class="modal-actions"><button type="button" class="button button-quiet" id="cancelDeviceAuth">Cancel</button></div></section></div>`;
    document.querySelector('#authDeviceClose')?.addEventListener('click', cancelMicrosoftSignIn);
    document.querySelector('#cancelDeviceAuth')?.addEventListener('click', cancelMicrosoftSignIn);
    document.querySelector('#copyDeviceCode')?.addEventListener('click', async () => {
      try { await navigator.clipboard.writeText(device.userCode); toast('Verification code copied.', 'success'); }
      catch { toast('Clipboard access is unavailable.', 'error'); }
    });
    authPolling = true;
    const expiresAt = Date.now() + device.expiresIn * 1000;
    let pollInterval = device.interval;
    while (authPolling && Date.now() < expiresAt) {
      await new Promise((resolve) => setTimeout(resolve, pollInterval * 1000));
      if (!authPolling) break;
      const result = await call('poll_microsoft_sign_in', { clientId, deviceCode: device.deviceCode });
      if (result.status === 'authenticated') {
        minecraftAccount = result.account;
        authPolling = false;
        closeModal();
        renderPage();
        logEvent(`Authenticated Minecraft Java Edition account: ${minecraftAccount.username}.`, 'INFO');
        toast(`Connected ${minecraftAccount.username}.`, 'success');
        return;
      }
      const waiting = document.querySelector('#authWaiting');
      if (waiting) waiting.textContent = result.message || 'Waiting for Microsoft approval…';
      pollInterval = Math.max(pollInterval, Number(result.pollAfterSeconds || pollInterval));
    }
    if (authPolling) throw new Error('The Microsoft sign-in code expired. Start again.');
  } catch (error) {
    authPolling = false;
    closeModal();
    toast(String(error), 'error');
    logEvent(`Microsoft sign-in failed: ${String(error)}`, 'ERROR');
  } finally {
    const current = document.querySelector('#signInMinecraft');
    if (current) { current.disabled = false; current.innerHTML = `Sign in with Microsoft ${icons.arrow}`; }
  }
}

function cancelMicrosoftSignIn() {
  authPolling = false;
  closeModal();
}

async function signOutMinecraft() {
  try {
    await call('microsoft_sign_out');
    minecraftAccount = null;
    renderPage();
    logEvent('Signed out of Minecraft account.', 'INFO');
    toast('Minecraft account disconnected.', 'success');
  } catch (error) { toast(String(error), 'error'); }
}

function showMinecraftProgress(payload) {
  const panel = document.querySelector('#downloadProgress');
  if (!panel) return;
  panel.classList.remove('is-hidden');
  const phaseNames = { manifest: 'Checking version', metadata: 'Preparing version', client: 'Downloading game', libraries: 'Downloading libraries', assets: 'Downloading assets', java: 'Installing Java', loader: 'Installing mod loader', complete: 'Installation complete' };
  document.querySelector('#downloadProgressTitle').textContent = phaseNames[payload.phase] || 'Installing Minecraft';
  document.querySelector('#downloadProgressPercent').textContent = `${payload.percent || 0}%`;
  document.querySelector('#downloadProgressFill').style.width = `${payload.percent || 0}%`;
  document.querySelector('#downloadProgressDetail').textContent = payload.detail || 'Working…';
  if (payload.phase === 'complete') window.setTimeout(hideMinecraftProgress, 2600);
}

function hideMinecraftProgress() {
  document.querySelector('#downloadProgress')?.classList.add('is-hidden');
}

async function bindMinecraftEvents() {
  if (!isTauri || minecraftProgressUnlisten) return;
  try {
    minecraftProgressUnlisten = await listen('minecraft-progress', (event) => showMinecraftProgress(event.payload || {}));
  } catch (error) { logEvent(`Could not subscribe to download progress: ${String(error)}`, 'WARN'); }
}

function bindAudio() {
  const gain = document.querySelector('#previewGain');
  const pan = document.querySelector('#stereoPan');
  gain?.addEventListener('input', () => {
    document.querySelector('#gainValue').textContent = `${gain.value}%`;
    if (audioGain) audioGain.gain.value = Math.min(Number(gain.value) / 100, 1.6) * 0.18;
  });
  pan?.addEventListener('input', () => {
    const value = Number(pan.value);
    document.querySelector('#panValue').textContent = value === 0 ? 'CENTER' : value < 0 ? `${Math.abs(value)}% LEFT` : `${value}% RIGHT`;
    if (audioPanner) audioPanner.pan.value = value / 100;
  });
  document.querySelector('#testTone')?.addEventListener('click', playTestTone);
}

async function playTestTone() {
  try {
    if (!audioContext) audioContext = new (window.AudioContext || window.webkitAudioContext)();
    if (audioContext.state === 'suspended') await audioContext.resume();
    if (audioOscillator) { audioOscillator.stop(); audioOscillator = null; }
    audioOscillator = audioContext.createOscillator();
    audioGain = audioContext.createGain();
    audioPanner = audioContext.createStereoPanner();
    audioOscillator.type = 'sine';
    audioOscillator.frequency.value = 220;
    audioGain.gain.value = (Number(document.querySelector('#previewGain')?.value || 80) / 100) * 0.18;
    audioPanner.pan.value = Number(document.querySelector('#stereoPan')?.value || 0) / 100;
    audioOscillator.connect(audioGain).connect(audioPanner).connect(audioContext.destination);
    audioOscillator.start();
    audioOscillator.stop(audioContext.currentTime + 1.1);
    document.querySelector('#testTone').innerHTML = `${icons.play} Playing test tone`;
    setTimeout(() => { const button = document.querySelector('#testTone'); if (button) button.innerHTML = `${icons.play} Play test tone`; }, 1200);
  } catch (error) { toast(`Audio preview unavailable: ${String(error)}`, 'error'); }
}

async function initialize() {
  await loadState();
  if (isTauri) {
    try { minecraftAccount = await call('get_minecraft_account'); }
    catch (error) { logEvent(`Account status unavailable: ${String(error)}`, 'WARN'); }
    await bindMinecraftEvents();
  }
  shell();
  if (isTauri && state.instances.length) void refreshInstallationStatuses();
  logEvent('SlickLauncher interface initialized.', 'INFO');
  logEvent(isTauri ? 'Rust native bridge ready.' : 'Browser preview mode active; native commands are disabled.', 'INFO');
  document.body.classList.toggle('reduce-motion', Boolean(state.preferences?.reduceMotion));
  document.body.classList.toggle('compact-mode', Boolean(state.preferences?.compactMode));
}

initialize();
