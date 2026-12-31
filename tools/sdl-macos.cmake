include("${CMAKE_CURRENT_LIST_DIR}/sdl.cmake")
# Zeus runs its own XPC services. Have SDL build its dummy process
# implementation instead of the legacy Darwin spawn backend.
set(HAVE_POSIX_SPAWN OFF CACHE BOOL "" FORCE)
set(CMAKE_OSX_DEPLOYMENT_TARGET "27.0" CACHE STRING "" FORCE)
