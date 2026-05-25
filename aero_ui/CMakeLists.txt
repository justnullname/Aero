cmake_minimum_required(VERSION 3.25)
project(AeroUI VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
# DOD and Performance focus: No exceptions, no RTTI
set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} /EHs-c- /GR-")

# Find Vulkan
find_package(Vulkan REQUIRED)

# Add GLFW
set(GLFW_BUILD_DOCS OFF CACHE BOOL "" FORCE)
set(GLFW_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(GLFW_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
add_subdirectory(third_party/glfw)

# Add ImGui sources
set(IMGUI_DIR third_party/imgui)
set(IMGUI_SOURCES
    ${IMGUI_DIR}/imgui.cpp
    ${IMGUI_DIR}/imgui_demo.cpp
    ${IMGUI_DIR}/imgui_draw.cpp
    ${IMGUI_DIR}/imgui_tables.cpp
    ${IMGUI_DIR}/imgui_widgets.cpp
    ${IMGUI_DIR}/backends/imgui_impl_glfw.cpp
    ${IMGUI_DIR}/backends/imgui_impl_vulkan.cpp
)

add_executable(AeroUI src/main.cpp src/decoder/ImageDecoder.cpp ${IMGUI_SOURCES})

target_include_directories(AeroUI PRIVATE 
    src 
    ${IMGUI_DIR} 
    ${IMGUI_DIR}/backends
)

target_link_libraries(AeroUI PRIVATE 
    Vulkan::Vulkan 
    glfw
)
