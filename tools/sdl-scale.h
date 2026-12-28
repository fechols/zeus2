/* Zeus 2 extension to SDL_render_vulkan.c. Each texture in the filter
 * chain is read exactly once per frame, before any overlays. Targets are
 * owned by the shell and kept through the presentation fence. */
static bool VULKAN_RunCommandQueue(SDL_Renderer *, SDL_RenderCommand *, void *, size_t);

bool Zeus_SDLFilter(SDL_Renderer *renderer, SDL_Texture *input, SDL_Texture *target,
                    int pass, const uint32_t *code, size_t size, float sharpness,
                    int width, int height);
bool Zeus_SDLFilter(SDL_Renderer *renderer, SDL_Texture *input, SDL_Texture *target,
                    int pass, const uint32_t *code, size_t size, float sharpness,
                    int width, int height)
{
    if (renderer->RunCommandQueue != VULKAN_RunCommandQueue) {
        return pass == -1 || SDL_SetError("Vulkan scaling unavailable");
    }
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    VULKAN_TextureData *src = (VULKAN_TextureData *)input->internal;
    // A minimized window can discard queued draws without executing them.
    src->zeusShader = 0;
    src->zeusTarget = NULL;
    if (pass == -1) return true;
    if (pass < 0 || pass >= 3) return SDL_SetError("Unknown Zeus filter");
    VULKAN_TextureData *dst = target ? (VULKAN_TextureData *)target->internal : NULL;
    int shader = NUM_SHADERS + pass;
    if (!d->fragmentShaderModules[shader]) {
        VkShaderModuleCreateInfo info = { 0 };
        info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
        info.pCode = code;
        info.codeSize = size;
        VkResult result = vkCreateShaderModule(d->device, &info, NULL, &d->fragmentShaderModules[shader]);
        if (result != VK_SUCCESS) {
            SET_ERROR_CODE("vkCreateShaderModule()", result);
            return false;
        }
    }

    // Make the pipeline before queueing any filtering. This lets the
    // caller fall back to an ordinary copy if a GPU refuses a pipeline.
    VkFormat format = dst ? dst->mainImage.format : d->surfaceFormat.format;
    int i;
    for (i = 0; i < d->pipelineStateCount; i++) {
        if ((int)d->pipelineStates[i].shader == shader && d->pipelineStates[i].format == format) break;
    }
    if (i == d->pipelineStateCount) {
        VkRenderPass saved = d->currentRenderPass;
        d->currentRenderPass = dst ? dst->mainRenderpasses[VULKAN_RENDERPASS_LOAD] : d->renderPasses[VULKAN_RENDERPASS_LOAD];
        // CreatePipelineState may relocate the pipeline array.
        d->currentPipelineState = NULL;
        bool ok = VULKAN_CreatePipelineState(renderer, (VULKAN_Shader)shader, d->pipelineLayout,
            d->descriptorSetLayout, SDL_BLENDMODE_NONE, VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST, format) != NULL;
        d->currentRenderPass = saved;
        if (!ok) return false;
    }
    src->zeusShader = shader;
    src->zeusTarget = dst;
    src->zeusWidth = width;
    src->zeusHeight = height;
    src->zeusSharpness = sharpness;
    return true;
}

// SDL_SetRenderTarget issues a batch and waits for the whole queue. Here
// each offscreen draw stays in the swapchain submission. Explicit barriers
// close the prior pass and make its output available to the next sampler.
static bool Zeus_DrawTexture(SDL_Renderer *renderer, SDL_RenderCommand *cmd,
                             VULKAN_DrawStateCache *cache, size_t start, size_t count)
{
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    VULKAN_TextureData *src = (VULKAN_TextureData *)cmd->data.draw.texture->internal;
    VULKAN_TextureData *dst = (VULKAN_TextureData *)src->zeusTarget;
    SDL_Rect saved = d->currentViewport;
    if (dst) {
        VULKAN_EnsureCommandBuffer(d);
        VULKAN_RecordPipelineImageBarrier(d, VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, dst->mainImage.image, &dst->mainImage.imageLayout);
        d->textureRenderTarget = dst;
        d->currentViewport.x = d->currentViewport.y = 0;
        d->currentViewport.w = dst->width;
        d->currentViewport.h = dst->height;
        d->viewportDirty = d->cliprectDirty = true;
    }
    bool ok = VULKAN_SetCopyState(renderer, cmd, NULL, cache);
    if (ok) VULKAN_DrawPrimitives(renderer, VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST, start, count);
    if (dst) {
        VULKAN_RecordPipelineImageBarrier(d, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_SHADER_READ_BIT,
            VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, dst->mainImage.image, &dst->mainImage.imageLayout);
        d->textureRenderTarget = NULL;
        d->currentViewport = saved;
        d->viewportDirty = d->cliprectDirty = true;
    }
    src->zeusTarget = NULL;
    src->zeusShader = 0;
    return ok;
}
