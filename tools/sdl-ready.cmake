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
    string(REPLACE "uint32_t currentSwapchainImageIndex;" "bool pendingAcquisition; uint32_t currentSwapchainImageIndex;" before "${before}")
    string(REPLACE "VULKAN_AcquireNextSwapchainImage(SDL_Renderer *renderer)"
        "VULKAN_AcquireNextSwapchainImage(SDL_Renderer *renderer, Uint64 timeout)" before "${before}")
    string(REPLACE "VULKAN_AcquireNextSwapchainImage(renderer);" "rendererData->pendingAcquisition = false; VULKAN_AcquireNextSwapchainImage(renderer, UINT64_MAX);" before "${before}")
    string(REPLACE "rendererData->swapchain, UINT64_MAX," "rendererData->swapchain, timeout," before "${before}")
    string(REPLACE "SET_ERROR_CODE(\"vkAcquireNextImageKHR()\", result);"
        "if (result != VK_TIMEOUT && result != VK_NOT_READY) { SET_ERROR_CODE(\"vkAcquireNextImageKHR()\", result); }" before "${before}")
    set(poll [=[
        rendererData->pendingAcquisition = true;
    }
    return true;
}

// Zeus 2 extension. 1 = ready, 0 = still waiting, -1 = device error.
int Zeus_SDLReady(SDL_Renderer *renderer, Uint64 timeout);
int Zeus_SDLReady(SDL_Renderer *renderer, Uint64 timeout)
{
    if (renderer->RenderPresent != VULKAN_RenderPresent) return 1;
    VULKAN_RenderData *d = (VULKAN_RenderData *)renderer->internal;
    if (!d->pendingAcquisition) return 1;
    Uint64 start = SDL_GetTicksNS();
    VkResult r = vkWaitForFences(d->device, 1, &d->fences[d->currentCommandBufferIndex], VK_TRUE, timeout);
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
    set(copy "${CMAKE_CURRENT_BINARY_DIR}/SDL_render_vulkan_zeus.c")
    file(WRITE "${copy}" "// Modified for Zeus 2 input scheduling.\n${before}${poll}${after}")
    set_source_files_properties("${source}" PROPERTIES HEADER_FILE_ONLY TRUE)
    set_source_files_properties("${copy}" PROPERTIES INCLUDE_DIRECTORIES "${dir}")
    target_sources(SDL3-static PRIVATE "${copy}")
endfunction()
cmake_language(DEFER CALL zeus_sdl_ready)
