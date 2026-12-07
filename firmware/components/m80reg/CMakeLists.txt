# Registration seams for features (include/m80_reg.h). Portable C, also compiled by firmware/test/host (test_host/).
# Plain idf_component_register: this component only defines the registries, it registers nothing itself.
idf_component_register(
    SRCS m80_reg.c
    INCLUDE_DIRS include
    REQUIRES m80link
)
