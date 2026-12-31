/* Single-precision source compatibility profile. Both dimension-specific
 * headers may also be included together. */
#pragma once
#if defined(RAPIER_F64) || (defined(RAPIER_DIM2) && defined(RAPIER_DIM3))
#error Choose a single f32 Rapier profile
#endif
#ifndef RAPIER_F32
#define RAPIER_F32
#endif
#if !defined(RAPIER_DIM2) && !defined(RAPIER_DIM3)
#define RAPIER_DIM3
#endif
#if defined(RAPIER_DIM2)
#include <rapier/rapier2d.h>
#define RAPIER_FN(name) r2##name
#define RAPIER_TYPE(name) R2##name
#define RAPIER_CONST(name) R2_##name
#else
#include <rapier/rapier3d.h>
#define RAPIER_FN(name) r3##name
#define RAPIER_TYPE(name) R3##name
#define RAPIER_CONST(name) R3_##name
#endif
