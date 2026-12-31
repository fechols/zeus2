// Serve only test assets and the locked npm package through Playwright's
// request interception. No network access or local server is needed.
import { chromium } from 'playwright';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
const folder = resolve(process.argv[2]);
const pkg = fileURLToPath(new URL('node_modules/three/', import.meta.url));
const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader'] });
try {
    const page = await browser.newPage();
    page.on('pageerror', e => console.error(e));
    await page.route('**/*', async route => {
        const url = new URL(route.request().url());
        if (url.origin !== 'http://localhost') return route.abort();
        if (url.pathname === '/')
            return route.fulfill({
                contentType: 'text/html',
                body:
                    '<script type="importmap">' +
                    JSON.stringify({
                        imports: {
                            three: '/pkg/build/three.module.js',
                            'three/webgpu': '/pkg/build/three.webgpu.js',
                            'three/addons/': '/pkg/examples/jsm/'
                        }
                    }) +
                    '</script><body></body>'
            });
        const location = decodeURIComponent(url.pathname.slice(1));
        const [base, name] = location.startsWith('pkg/') ? [pkg, location.slice(4)] : [folder, location];
        const file = resolve(base, name);
        if (!file.startsWith(resolve(base) + sep)) return route.abort();
        return route.fulfill({ path: file });
    });
    await page.goto('http://localhost/');
    const photo = await page.evaluate(() => {
        const canvas = document.createElement('canvas');
        canvas.width = 3;
        canvas.height = 4;
        canvas.getContext('2d').fillRect(0, 0, 3, 4);
        return canvas.toDataURL('image/jpeg').split(',')[1];
    });
    writeFileSync(resolve(folder, 'photo.jpg'), Buffer.from(photo, 'base64'));
    const result = await page.evaluate(
        async spec => {
            const { exercise } = await import('./shared.js');
            const test = await exercise(spec);
            return new Promise((resolve, reject) => {
                setTimeout(() => reject(Error('Animation timeout')), 15000);
                test.frames(resolve).catch(reject);
            });
        },
        JSON.parse(readFileSync(resolve(folder, 'three.json')))
    );
    console.log(JSON.stringify(result));
} finally {
    await browser.close();
}
