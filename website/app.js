// Hero preview switcher
const stageImgs = [...document.querySelectorAll('.stage-frame img')];
const stageTabs = [...document.querySelectorAll('.stage-tabs button')];
const stageCaption = document.querySelector('#stageCaption');

function setStage(index) {
  stageImgs.forEach((img, i) => img.classList.toggle('is-active', i === index));
  stageTabs.forEach((btn, i) => btn.setAttribute('aria-selected', String(i === index)));
  if (stageCaption && stageImgs[index]) {
    stageCaption.textContent = stageImgs[index].dataset.caption || '';
  }
}

stageTabs.forEach((btn) => {
  btn.addEventListener('click', () => setStage(Number(btn.dataset.stage)));
});

// Dual Skin System tabs
const skinTabs = [...document.querySelectorAll('.skin-switch button')];
const skinPanels = [...document.querySelectorAll('.skin-panel')];

skinTabs.forEach((btn) => {
  btn.addEventListener('click', () => {
    const target = btn.dataset.skin;
    skinTabs.forEach((t) => t.setAttribute('aria-selected', String(t === btn)));
    skinPanels.forEach((p) => {
      const active = p.dataset.skinPanel === target;
      p.hidden = !active;
      p.classList.toggle('is-active', active);
    });
  });
});

// Gallery category filters
const filterButtons = [...document.querySelectorAll('.filter-pills button')];
const galleryItems = [...document.querySelectorAll('#galleryGrid .shot')];

filterButtons.forEach((btn) => {
  btn.addEventListener('click', () => {
    const cat = btn.dataset.filter;
    filterButtons.forEach((b) => b.classList.toggle('is-active', b === btn));
    galleryItems.forEach((item) => {
      item.hidden = cat !== 'all' && item.dataset.cat !== cat;
    });
  });
});

// Lightbox viewer
const lightbox = document.querySelector('#lightbox');
const lbImg = document.querySelector('#lbImg');
const lbCaption = document.querySelector('#lbCaption');
let lbList = [];
let lbIndex = 0;

function visibleShots() {
  return [...document.querySelectorAll('[data-lightbox]')].filter((el) => !el.hidden && el.offsetParent !== null);
}

function showLightbox(index) {
  if (!lbList.length) return;
  lbIndex = (index + lbList.length) % lbList.length;
  const fig = lbList[lbIndex];
  const img = fig.querySelector('img');
  const cap = fig.querySelector('figcaption');
  lbImg.src = img.currentSrc || img.src;
  lbImg.alt = img.alt;
  lbCaption.textContent = cap ? cap.textContent : img.alt;
  lightbox.hidden = false;
  document.body.style.overflow = 'hidden';
}

function closeLightbox() {
  lightbox.hidden = true;
  document.body.style.overflow = '';
}

document.addEventListener('click', (e) => {
  const shot = e.target.closest('[data-lightbox]');
  if (shot) {
    lbList = visibleShots();
    const idx = lbList.indexOf(shot);
    showLightbox(idx >= 0 ? idx : 0);
  }
});

lightbox.querySelector('.lb-close').addEventListener('click', closeLightbox);
lightbox.querySelector('.lb-prev').addEventListener('click', () => showLightbox(lbIndex - 1));
lightbox.querySelector('.lb-next').addEventListener('click', () => showLightbox(lbIndex + 1));
lightbox.addEventListener('click', (e) => {
  if (e.target === lightbox) closeLightbox();
});
window.addEventListener('keydown', (e) => {
  if (lightbox.hidden) return;
  if (e.key === 'Escape') closeLightbox();
  if (e.key === 'ArrowLeft') showLightbox(lbIndex - 1);
  if (e.key === 'ArrowRight') showLightbox(lbIndex + 1);
});

// Video tour chapter controls
const film = document.querySelector('#film');
const chapters = [...document.querySelectorAll('.chapters button')];
if (film) {
  for (const link of document.querySelectorAll('[data-start]')) {
    link.addEventListener('click', () => {
      film.currentTime = Number(link.dataset.start);
      film.play().catch(() => film.focus());
    });
  }
  film.addEventListener('timeupdate', () => {
    const active = chapters.findLast((btn) => Number(btn.dataset.start) <= film.currentTime);
    chapters.forEach((btn) => btn.setAttribute('aria-current', String(active === btn)));
  });
}
