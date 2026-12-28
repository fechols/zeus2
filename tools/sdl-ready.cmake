# SDL 3.4.22 immediately waits for the next backbuffer at the end of
# RenderPresent. Defer just these waits to the input loop. No other thread
# enters SDL's video API. This is a modified copy, built in the build tree.
function(zeus_sdl_ready)
    set(dir "${CMAKE_CURRENT_SOURCE_DIR}/src/render/vulkan")
    set(source "${dir}/SDL_render_vulkan.c")
    file(READ "${source}" code)
    string(FIND "${code}" "        // Wait for previous time this command buffer" start)
    string(FIND "${code}" "static bool VULKAN_SetVSync(SDL_Renderer *renderer, const int vsync)\n{" end)
    if(start LESS 0 OR end LESS start)
        message(FATAL_ERROR "Review the Zeus input loop against the new SDL Vulkan presenter")
    endif()
    string(SUBSTRING "${code}" 0 ${start} before)
    string(SUBSTRING "${code}" ${end} -1 after)
    string(REPLACE "uint32_t currentSwapchainImageIndex;" "bool pendingAcquisition, doubleBuffered; uint32_t currentSwapchainImageIndex;" before "${before}")
    string(REPLACE "VULKAN_AcquireNextSwapchainImage(SDL_Renderer *renderer)"
        "VULKAN_AcquireNextSwapchainImage(SDL_Renderer *renderer, Uint64 timeout)" before "${before}")
    string(REPLACE "VULKAN_AcquireNextSwapchainImage(renderer);" "rendererData->pendingAcquisition = false; VULKAN_AcquireNextSwapchainImage(renderer, UINT64_MAX);" before "${before}")
    string(REPLACE "rendererData->swapchain, UINT64_MAX," "rendererData->swapchain, timeout," before "${before}")
    string(REPLACE "SET_ERROR_CODE(\"vkAcquireNextImageKHR()\", result);"
        "if (result != VK_TIMEOUT && result != VK_NOT_READY) { SET_ERROR_CODE(\"vkAcquireNextImageKHR()\", result); }" before "${before}")
    # The renderer is zero-initialized, including for the first shelf frame.
    # Request a total image count instead of adding queue depth to the minimum.
    set(create "static VkResult VULKAN_CreateSwapChain(SDL_Renderer *renderer, int w, int h)")
    set(old_count [=[    rendererData->swapchainDesiredImageCount = rendererData->surfaceCapabilities.minImageCount + SDL_VULKAN_FRAME_QUEUE_DEPTH;
    if ((rendererData->swapchainDesiredImageCount > rendererData->surfaceCapabilities.maxImageCount) &&
        (rendererData->surfaceCapabilities.maxImageCount > 0)) {
        rendererData->swapchainDesiredImageCount = rendererData->surfaceCapabilities.maxImageCount;
    }]=])
    string(FIND "${before}" "${create}" create_at)
    string(FIND "${before}" "${old_count}" count_at)
    if(create_at LESS 0 OR count_at LESS create_at OR NOT before MATCHES "swapchainCreateInfo.minImageCount = rendererData->swapchainDesiredImageCount")
        message(FATAL_ERROR "Review Vulkan swapchain image selection for this version of SDL")
    endif()
    set(image_count [=[
Uint32 Zeus_SDLImageCount(bool doubleBuffered, Uint32 minimum, Uint32 maximum);
Uint32 Zeus_SDLImageCount(bool doubleBuffered, Uint32 minimum, Uint32 maximum)
{
    Uint32 count = doubleBuffered ? 2 : 3;
    if (count < minimum) return minimum;
    return maximum && count > maximum ? maximum : count;
}

]=])
    string(REPLACE "${create}" "${image_count}${create}" before "${before}")
    string(REPLACE "${old_count}" [=[    rendererData->swapchainDesiredImageCount = Zeus_SDLImageCount(rendererData->doubleBuffered,
        rendererData->surfaceCapabilities.minImageCount, rendererData->surfaceCapabilities.maxImageCount);]=] before "${before}")
    # A command buffer fence can fire while presentation still waits on its
    # semaphore. Reacquiring the same image makes that semaphore safe to reuse.
    # Keep both submit paths and the matching present indexed by that image.
    string(REGEX MATCHALL "renderingFinishedSemaphores\\[rendererData->currentCommandBufferIndex\\]" uses "${before}")
    list(LENGTH uses use_count)
    if(NOT use_count EQUAL 3)
        message(FATAL_ERROR "Review Vulkan presentation semaphore reuse for this version of SDL")
    endif()
    string(REPLACE "renderingFinishedSemaphores[rendererData->currentCommandBufferIndex]"
        "renderingFinishedSemaphores[rendererData->currentSwapchainImageIndex]" before "${before}")
    # The first swapchain can precede SDL_SetRenderVSync. Require FIFO at
    # creation, including every recreation after a resize or mode change.
    string(FIND "${before}" "    VkPresentModeKHR presentMode = VK_PRESENT_MODE_FIFO_KHR;" mode)
    string(FIND "${before}" "    VkCompositeAlphaFlagsKHR compositeAlphaFlag = 0;" alpha)
    if(mode LESS 0 OR alpha LESS mode OR NOT before MATCHES "swapchainCreateInfo.presentMode = presentMode")
        message(FATAL_ERROR "Review Vulkan FIFO selection for this version of SDL")
    endif()
    string(SUBSTRING "${before}" 0 ${mode} prefix)
    string(SUBSTRING "${before}" ${alpha} -1 suffix)
    set(before "${prefix}    const VkPresentModeKHR presentMode = VK_PRESENT_MODE_FIFO_KHR;\n${suffix}")
    set(poll [=[
        rendererData->pendingAcquisition = true;
    }
    return true;
}

// Called between frames. SDL rebuilds the swapchain at the next draw,
// just as it does after a resize.
void Zeus_SDLSetDoubleBuffered(SDL_Renderer *renderer, bool enabled);
void Zeus_SDLSetDoubleBuffered(SDL_Renderer *renderer, bool enabled)
{
    if (renderer->RenderPresent != VULKAN_RenderPresent) return;
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    if (d->doubleBuffered != enabled) {
        d->doubleBuffered = enabled;
        d->recreateSwapchain = true;
    }
}

bool Zeus_SDLGetSwapchain(SDL_Renderer *renderer, bool *doubleBuffered, Uint32 *requested, Uint32 *actual);
bool Zeus_SDLGetSwapchain(SDL_Renderer *renderer, bool *doubleBuffered, Uint32 *requested, Uint32 *actual)
{
    if (renderer->RenderPresent != VULKAN_RenderPresent) return false;
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    if (!d->swapchain) return false;
    *doubleBuffered = d->doubleBuffered;
    *requested = d->swapchainDesiredImageCount;
    *actual = d->swapchainImageCount;
    return true;
}

// Only used after the last present. Do not acquire another image on exit,
// since a minimized window can stay undrawable indefinitely.
bool Zeus_SDLFinishCaptures(SDL_Renderer *renderer);
bool Zeus_SDLFinishCaptures(SDL_Renderer *renderer)
{
    if (renderer->RenderPresent != VULKAN_RenderPresent) return false;
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    return d->device && vkQueueWaitIdle(d->graphicsQueue) == VK_SUCCESS;
}

// Zeus 2 extension. 1 = ready, 0 = still waiting, -1 = device error.
int Zeus_SDLReady(SDL_Renderer *renderer, Uint64 timeout);
int Zeus_SDLReady(SDL_Renderer *renderer, Uint64 timeout)
{
    if (renderer->RenderPresent != VULKAN_RenderPresent) return 1;
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    if (!d->pendingAcquisition) return 1;
    Uint64 start = SDL_GetTicksNS();
    // The preceding submission sampled the game's shared image. The game
    // may reuse it once the shell has replaced it and this fence has fired.
    Uint32 previous = (d->currentCommandBufferIndex + d->swapchainImageCount - 1) % d->swapchainImageCount;
    VkResult r = vkWaitForFences(d->device, 1, &d->fences[previous], VK_TRUE, timeout);
    if (r == VK_TIMEOUT) return 0;
    if (r != VK_SUCCESS) {
        if (r == VK_ERROR_DEVICE_LOST) VULKAN_HandleDeviceLost(renderer);
        SET_ERROR_CODE("vkWaitForFences()", r);
        return -1;
    }
    Uint64 spent = SDL_GetTicksNS() - start;
    r = VULKAN_AcquireNextSwapchainImage(renderer, spent < timeout ? timeout - spent : 0);
    if (r == VK_TIMEOUT || r == VK_NOT_READY) return 0;
    if (r == VK_ERROR_OUT_OF_DATE_KHR || r == VK_ERROR_SURFACE_LOST_KHR) {
        // A minimized window can have zero extent until restored.
        d->recreateSwapchain = true;
        d->pendingAcquisition = false;
        return 1;
    }
    if (r != VK_SUCCESS && r != VK_SUBOPTIMAL_KHR) return -1;
    d->pendingAcquisition = false;
    return 1;
}

]=])
    # Record a screenshot into the normal presentation command buffer.
    # Reuse SDL's allocation and layout barriers, without its synchronous
    # IssueBatch. The caller collects after the same fence as the picture.
    string(FIND "${code}" "static SDL_Surface *VULKAN_RenderReadPixels(SDL_Renderer *renderer, const SDL_Rect *rect)\n{" capture_start)
    string(FIND "${code}" "    // We need to issue the command list for the copy to finish" split)
    string(FIND "${code}" "    // Transition the render target back to a render target" resume)
    string(FIND "${code}" "    output = SDL_DuplicatePixels(" capture_end)
    if(capture_start LESS 0 OR split LESS capture_start OR resume LESS split OR capture_end LESS resume)
        message(FATAL_ERROR "Review Zeus screenshot recording for this version of SDL")
    endif()
    math(EXPR count "${split}-${capture_start}")
    string(SUBSTRING "${code}" ${capture_start} ${count} record)
    math(EXPR count "${capture_end}-${resume}")
    string(SUBSTRING "${code}" ${resume} ${count} barrier)
    string(REPLACE "static SDL_Surface *VULKAN_RenderReadPixels" "void *Zeus_SDLCapture" record "${record}")
    string(REPLACE "SDL_Surface *output;" "ZeusCapture *shot;" record "${record}")
    string(REPLACE "    VULKAN_EnsureCommandBuffer(rendererData);" "    if (renderer->RenderPresent != VULKAN_RenderPresent || !SDL_FlushRenderer(renderer)) return NULL;
    VULKAN_EnsureCommandBuffer(rendererData);" record "${record}")
    string(REPLACE "    // Make sure the source" "    shot = SDL_malloc(sizeof(*shot));
    if (!shot) { VULKAN_DestroyBuffer(rendererData, &readbackBuffer); return NULL; }
    // Make sure the source" record "${record}")
    string(REPLACE "VK_ACCESS_TRANSFER_WRITE_BIT," "VK_ACCESS_TRANSFER_READ_BIT," barrier "${barrier}")
    string(APPEND poll "
typedef struct { VULKAN_Buffer buffer; SDL_PixelFormat format; int w, h, pitch; } ZeusCapture;
void *Zeus_SDLCapture(SDL_Renderer *renderer, const SDL_Rect *rect);
bool Zeus_SDLCollect(SDL_Renderer *renderer, void *ticket, unsigned char *rgba);
${record}${barrier}
    shot->buffer = readbackBuffer;
    shot->format = VULKAN_VkFormatToSDLPixelFormat(vkFormat);
    shot->w = rect->w;
    shot->h = rect->h;
    shot->pitch = (int)length;
    return shot;
}
bool Zeus_SDLCollect(SDL_Renderer *renderer, void *ticket, unsigned char *rgba)
{
    ZeusCapture *shot = ticket;
    bool ok = rgba && SDL_ConvertPixels(shot->w, shot->h, shot->format, shot->buffer.mappedBufferPtr,
        shot->pitch, SDL_PIXELFORMAT_RGBA32, rgba, shot->w * 4);
    VULKAN_DestroyBuffer((VULKAN_RenderData *)renderer->internal, &shot->buffer);
    SDL_free(shot);
    return ok;
}
")
    # Extend the game texture draw only. Keep the three extra modules lazy,
    # share the RGB vertex shader, and let SDL own the pipeline cache.
    foreach(anchor "VULKAN_Image mainImage;" "fragmentShaderModules[NUM_SHADERS]"
            "rendererData->vertexShaderModules[shader] :" "VULKAN_Shader shader = SelectShader(shader_constants, yuv);"
            "VULKAN_SetupShaderConstants(renderer, cmd, texture, &constants);"
            "static bool VULKAN_RunCommandQueue(" "VULKAN_SetCopyState(renderer, cmd, NULL, &stateCache);"
            "VkFormat format = rendererData->surfaceFormat.format;")
        string(FIND "${before}" "${anchor}" found)
        if(found LESS 0)
            message(FATAL_ERROR "Review Zeus scaling against SDL: missing ${anchor}")
        endif()
    endforeach()
    string(REPLACE "VULKAN_Image mainImage;" "VULKAN_Image mainImage;
    void *zeusTarget;
    int zeusShader, zeusWidth, zeusHeight;
    float zeusSharpness;" before "${before}")
    string(REPLACE "ShaderModules[NUM_SHADERS]" "ShaderModules[NUM_SHADERS + 3]" before "${before}")
    string(REPLACE "i < NUM_SHADERS; i++) {
        if (rendererData->vertexShaderModules" "i < NUM_SHADERS + 3; i++) {
        if (rendererData->vertexShaderModules" before "${before}")
    string(REPLACE "rendererData->vertexShaderModules[shader] :" "rendererData->vertexShaderModules[shader >= NUM_SHADERS ? SHADER_RGB : shader] :" before "${before}")
    string(REPLACE "VkFormat format = rendererData->surfaceFormat.format;"
        "VkFormat format = rendererData->textureRenderTarget ? rendererData->textureRenderTarget->mainImage.format : rendererData->surfaceFormat.format;" before "${before}")
    string(REPLACE "VULKAN_Shader shader = SelectShader(shader_constants, yuv);"
        "VULKAN_Shader shader = shader_constants && shader_constants->texture_type < 0 ?
        (VULKAN_Shader)(int)(-shader_constants->texture_type) : SelectShader(shader_constants, yuv);" before "${before}")
    string(REPLACE "VULKAN_SetupShaderConstants(renderer, cmd, texture, &constants);"
        "VULKAN_SetupShaderConstants(renderer, cmd, texture, &constants);
    if (textureData->zeusShader) {
        constants.texture_type = (float)-textureData->zeusShader;
        constants.texel_width = (float)textureData->zeusWidth;
        constants.texel_height = (float)textureData->zeusHeight;
        constants.texture_width = textureData->zeusSharpness;
    }" before "${before}")
    string(REPLACE "static bool VULKAN_RunCommandQueue(" "#include \"sdl-scale.h\"\nstatic bool VULKAN_RunCommandQueue(" before "${before}")
    string(REPLACE "VULKAN_SetCopyState(renderer, cmd, NULL, &stateCache);"
        "if (!Zeus_DrawTexture(renderer, cmd, &stateCache, start, count)) return false;
                    cmd = finalcmd;
                    break;" before "${before}")
    set(copy "${CMAKE_CURRENT_BINARY_DIR}/SDL_render_vulkan_zeus.c")
    file(WRITE "${copy}" "// Modified for Zeus 2 input scheduling.\n${before}${poll}${after}")
    set_source_files_properties("${source}" PROPERTIES HEADER_FILE_ONLY TRUE)
    set_source_files_properties("${copy}" PROPERTIES INCLUDE_DIRECTORIES "${dir};${CMAKE_CURRENT_FUNCTION_LIST_DIR}")
    target_sources(SDL3-static PRIVATE "${copy}")
endfunction()
cmake_language(DEFER CALL zeus_sdl_ready)
