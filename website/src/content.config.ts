import { defineCollection } from 'astro:content';
import { glob } from 'astro/loaders';
import { z } from 'astro/zod';

const docs = defineCollection({
  loader: glob({
    pattern: '**/*.md',
    base: '../docs',
    generateId: ({ entry }) => entry.slice(0, -3),
  }),
  schema: z.object({
    title: z.string().min(1),
    description: z.string().min(1),
    order: z.number().int(),
    status: z.enum(['published', 'unreleased', 'draft']).default('published'),
  }),
});
export const collections = { docs };
