export async function toggleNativePiP(video: HTMLVideoElement | null, notify: (message: string) => void) {
  if (!video || !video.videoWidth) return notify('Wait for the video to load before using Picture in Picture.');
  const safari = video as HTMLVideoElement & {
    webkitPresentationMode?: string;
    webkitSupportsPresentationMode?: (mode: string) => boolean;
    webkitSetPresentationMode?: (mode: string) => void;
  };
  try {
    if (document.pictureInPictureElement === video) {
      await document.exitPictureInPicture();
    } else if (document.pictureInPictureEnabled && video.requestPictureInPicture) {
      await video.requestPictureInPicture();
    } else if (safari.webkitSetPresentationMode && safari.webkitSupportsPresentationMode?.('picture-in-picture')) {
      safari.webkitSetPresentationMode(safari.webkitPresentationMode === 'picture-in-picture' ? 'inline' : 'picture-in-picture');
    } else {
      notify('Picture in Picture is unavailable in this browser or embedded player.');
    }
  } catch {
    notify('Picture in Picture was blocked. Check your browser permissions and try again.');
  }
}
