// Keep SPIRV-Tools types and ownership on the C++ side.
#include "spirv-tools/libspirv.h"
#include <stdint.h>
#include <string.h>

extern "C" {

static void copy_message(spv_diagnostic diagnostic, const char* otherwise, char* message, size_t room) {
    if (room == 0) {
        return;
    }
    const char* text = diagnostic && diagnostic->error ? diagnostic->error : otherwise;
    size_t n = strlen(text);
    if (n >= room) {
        n = room - 1;
    }
    memcpy(message, text, n);
    message[n] = 0;
}

// 0 if the module is valid for Vulkan 1.3; otherwise the validator's
// message (cut to `room` bytes, ended by a zero) and not 0.
int zeus_spirv_validate(const uint32_t* words, size_t count, char* message, size_t room) {
    spv_context context = spvContextCreate(SPV_ENV_VULKAN_1_3);
    spv_validator_options options = spvValidatorOptionsCreate();
    if (!context || !options) {
        spvValidatorOptionsDestroy(options);
        spvContextDestroy(context);
        return 1;
    }
    spv_const_binary_t binary = {words, count};
    spv_diagnostic diagnostic = nullptr;
    spv_result_t result = spvValidateWithOptions(context, options, &binary, &diagnostic);
    if (result != SPV_SUCCESS) {
        copy_message(diagnostic, "the module is not valid SPIR-V", message, room);
    }
    spvDiagnosticDestroy(diagnostic);
    spvValidatorOptionsDestroy(options);
    spvContextDestroy(context);
    return result == SPV_SUCCESS ? 0 : 1;
}

}
