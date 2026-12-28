/* Shared RGBA8 surface for the Spin and FXAA examples. */
static int width, height, requested_width, pending_width;
static void resized_targets(void);

/* Keep drawing at the old aspect until the new surface is ready. If
 * another resize arrives in the meantime, only request the latest width. */
static void resized(const Event *e) {
    (void)e;
    requested_width = windowInnerWidth();
}
static void configured(WebPromise p, void *user) {
    (void)user;
    if (!webPromiseGetError(p)) {
        width = pending_width;
        resized_targets();
    }
    pending_width = 0;
}
static WGPUSurfaceConfiguration configuration(int w) {
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = device;
    config.format = WGPUTextureFormat_RGBA8Unorm;
    config.width = w;
    config.height = height;
    return config;
}

static void update_surface(void) {
    if (requested_width && !pending_width) {
        if (requested_width != width) {
            pending_width = requested_width;
            WGPUSurfaceConfiguration config = configuration(pending_width);
            WebPromise p = webSurfaceConfigureAsync(surface, &config);
            if (!webPromiseThen(p, configured, NULL)) exit(1);
            webPromiseRelease(p);
        }
        requested_width = 0;
    }
}

static void configure_surface(void) {
    width = windowInnerWidth();
    height = windowInnerHeight();
    addEventListener(EVENT_RESIZE, resized);
    WGPUSurfaceConfiguration config = configuration(width);
    wgpuSurfaceConfigure(surface, &config);
}
