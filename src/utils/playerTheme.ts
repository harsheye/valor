// Keep the stored OLED Black id so existing profiles inherit OLED Special.
export const defaultTheme = 'oled-black';

export function isOledSpecial(theme?: string) {
  const override = typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('theme');
  return (override && !override.startsWith('{') ? override : theme || defaultTheme) === defaultTheme;
}

export function playerForTheme(theme?: string, preference?: string) {
  return isOledSpecial(theme) || preference === 'classic' ? 'classic' : 'netflix';
}
