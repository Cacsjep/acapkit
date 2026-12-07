// Which file of a release the website offers. Used by the build (Node) and by the page itself.
// A signed package wins over an unsigned one. Axis signing gives the file back with "signed_"
// before its name; "_signed.eap" at the end is accepted too.

/** The package among a release's files: `{ name, url, signed }`, or undefined when it holds none. */
export function pick(assets) {
  const list = (assets || []).filter((a) => /\.eap$/i.test(a.name || ''));
  const signed = list.find((a) => /^signed_/i.test(a.name) || /_signed\.eap$/i.test(a.name));
  const found = signed || list[0];
  return found && { name: found.name, url: found.browser_download_url, signed: !!signed };
}

/** What the page shows for a release as GitHub describes it: `{ version, url, signed }`. */
export function offer(release, repo) {
  const file = pick(release?.assets);
  return {
    version: String(release?.tag_name || '').replace(/^v/, ''),
    url: file?.url || `https://github.com/${repo}/releases/latest`,
    signed: !!file?.signed,
  };
}
