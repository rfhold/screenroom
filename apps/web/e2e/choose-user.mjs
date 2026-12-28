/** @param {import('@playwright/test').Page} page @param {string} [name] */
export async function chooseUser(page, name = process.env.SCREENROOM_E2E_USER_NAME) {
  if (!name) throw new Error('Set SCREENROOM_E2E_USER_NAME to the approved local account display name.');
  await page.addInitScript(expected => {
    const observer = new MutationObserver(() => {
      const choices = Array.from(document.querySelectorAll('button[data-local-user]'))
        .filter(button => button.textContent === expected);
      if (choices.length !== 1 || !(choices[0] instanceof HTMLButtonElement) || choices[0].disabled) return;
      observer.disconnect();
      choices[0].click();
    });
    observer.observe(document, { childList: true, subtree: true, attributes: true });
  }, name);
}
