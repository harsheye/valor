const player = document.querySelector('#film');
const chapters = [...document.querySelectorAll('.chapters button')];
for (const link of document.querySelectorAll('[data-start]')) {
  link.addEventListener('click', () => {
    player.currentTime = Number(link.dataset.start);
    player.play().catch(() => player.focus());
  });
}
player.addEventListener('timeupdate', () => {
  const active = chapters.findLast(button => Number(button.dataset.start) <= player.currentTime);
  chapters.forEach(button => button.setAttribute('aria-current', String(active === button)));
});

function selectImage(images, buttons, index) {
  images.forEach((image, i) => {
    image.setAttribute('aria-hidden', String(i !== index));
    buttons[i].setAttribute('aria-pressed', String(i === index));
  });
}

const themes = document.querySelectorAll('.themes button');
themes.forEach((button, i) => button.onclick = () =>
  selectImage(document.querySelectorAll('.screen img'), themes, i));

const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const labels = {
  library: ['Netflix UI', 'This PC', 'History'],
  player: ['Shimmer morph', 'ZIP picker', '15× engine'],
  peer: ['Magnet peers', 'Playback', 'Next Episode'],
  server: ['API flow', 'Server grid', 'Integrations'],
  whatsnew: ["What's new", 'Stats & music']
};
for (const frame of document.querySelectorAll('.sequence')) {
  const images = [...frame.querySelectorAll('img')];
  const steps = document.createElement('div');
  steps.className = 'steps';
  frame.append(steps);
  let timer;
  const buttons = labels[frame.parentElement.id].map((label, i) => {
    const button = document.createElement('button');
    button.textContent = label;
    button.onclick = () => {
      observer.disconnect();
      clearTimeout(timer);
      selectImage(images, buttons, i);
    };
    steps.append(button);
    return button;
  });
  selectImage(images, buttons, 0);
  const observer = new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting || reduced.matches) return;
    observer.disconnect();
    let index = 0;
    function advance() {
      if (reduced.matches) return;
      selectImage(images, buttons, ++index);
      if (index < images.length - 1) timer = setTimeout(advance, 1800);
    }
    timer = setTimeout(advance, 1800);
  }, {threshold: 0.55});
  observer.observe(frame);
}
