import { getCollection } from 'astro:content';

const groups = new Map([
  ['getting-started', 'Getting started'],
  ['editor', 'Editor'],
  ['writing', 'Writing'],
  ['compilation', 'Compilation'],
  ['research', 'Research'],
  ['assistant', 'AI assistant'],
  ['collaboration', 'Collaboration'],
  ['reference', 'Reference'],
  ['development', 'Development'],
]);

export async function navigation() {
  const entries = await getCollection('docs', ({ data }) => data.status !== 'draft');
  const sections = new Map(groups);
  const pages = entries.map(({ id, data }) => {
    const group = id.includes('/') ? id.split('/')[0] : 'getting-started';
    if (!sections.has(group)) sections.set(group, group.replaceAll('-', ' '));
    const href = id === 'index' ? '/docs' : '/docs/' + id;
    return { id, group, href, title: id === 'index' ? 'Overview' : data.title, order: data.order };
  });
  pages.sort((a, b) => a.order - b.order || a.id.localeCompare(b.id));
  return [...sections]
    .map(([name, title]) => ({
      name,
      title,
      items: pages.filter((page) => page.group === name),
    }))
    .filter((section) => section.items.length);
}
