import {defineConfig} from 'vite';

// The gallery loads its decoder only if native video playback fails. Including
// it up front prevents a dev-server dependency reload during that first play.
export default defineConfig({optimizeDeps: {include: ['omggif']}});
