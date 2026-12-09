/// <reference types="vitest/config" />
import {defineConfig} from "vite";
import {sveltekit} from "@sveltejs/kit/vite";
import adapter from "@sveltejs/adapter-static";

// @ts-expect-error process is a nodejs global
import path from 'node:path';
import {storybookTest} from '@storybook/addon-vitest/vitest-plugin';
import {playwright} from '@vitest/browser-playwright';

const dirname = import.meta.dirname;

// More info at: https://storybook.js.org/docs/next/writing-tests/integrations/vitest-addon
const host = process.env.TAURI_DEV_HOST;
// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [
    // SvelteKit 3: configuration lives here instead of svelte.config.js
    sveltekit({
      adapter: adapter({
        fallback: "index.html",
      }),
      alias: {
        $lib: "src/lib",
        $components: "src/components",
        $utils: "src/lib/utils",
        $stores: "src/lib/stores",
        $types: "src/lib/types",
        $api: "src/lib/api"
      },
    }),
  ],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? {
      protocol: "ws",
      host,
      port: 1421
    } : undefined,
    watch: {
      ignored: ["**/src-tauri/**"]
    }
  },
  test: {
    projects: [{
      extends: true,
      plugins: [
        // The plugin will run tests for the stories defined in your Storybook config
        // See options at: https://storybook.js.org/docs/next/writing-tests/integrations/vitest-addon#storybooktest
        storybookTest({
          configDir: path.join(dirname, '.storybook')
        })],
      test: {
        name: 'storybook',
        browser: {
          enabled: true,
          headless: true,
          provider: playwright({}),
          instances: [{
            browser: 'chromium'
          }]
        }
      }
    }]
  }
}));