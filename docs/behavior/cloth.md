# Cloth

A cloth is a clip frame whose own outline is the surface its contents lie
on. The contents bend along the outline, inside as well as at the edges,
and can fold over creases drawn on it, as a label round the edges of a box.
It is a live effect on the clip frame: the frame and the contents keep their
own geometry, and everything below can be changed or taken off at any time.

## Turning it on

The cloth is off at first. Options > TraceDraw > Clip Frames > **Show the
cloth controls** (`settings.cloth_tools`) turns it on. Off:

- the clip frame bar has no Cloth, View, Background or Sticker, Frame Type has
  no Create Cloth, and Create Cloth is not listed among the rows of the
  context menus to customize;
- a selected cloth shows no grid, points, handles or checkerboard, and none of
  them answer the pointer;
- a drawing that holds a cloth still shows, prints and exports it bent. The
  contents are picked where they lie on it, and the effect can be taken off in
  the Effects docker.

## Making one

- On a clip frame: select it and turn on **Cloth** on the bar over it. What
  it holds becomes the cloth's background, spread corner to corner, in the
  same undo step.
- On an empty shape: right-click a closed object, Frame Type > **Create
  Cloth**. It becomes an empty clip frame on a cloth, one undo step, and can
  be shaped before anything is put in it. A checkerboard bent as the cloth
  bends shows on screen meanwhile; it is never printed or exported. The
  first contents put in become the background.
- The frame stays an ordinary object. Whatever tool changes its outline, the
  cloth follows.
- Extract Contents leaves an empty cloth with its corners, creases and
  wrinkles, ready for other contents.

## Controls

On the clip frame bar, with a cloth selected:

| Control | Default | Range | What it does |
|---|---|---|---|
| Cloth | off | on, off | lays the contents on the outline |
| Background / Sticker | first contents Background, later ones Sticker | | see below |
| Grid | 12 x 12 | 2 to 48 each way | columns and rows of points to pull; a finer grid keeps the pulls |
| Smooth Out | | | takes every pull away |
| Automatic Corners | on until a corner is dragged | | gives the choice of corners back to the cloth |
| Draw Crease | off | up to 64 creases | see below |
| Remove Creases | | | takes every crease away |
| Draw Wrinkle | off | handles for the first 256 | see below |
| Width | 5 % | 0.5 to 50 % of the box's shorter side | how far a wrinkle reaches |
| Strength | 60 % | 0 to 90 % | how much a wrinkle draws in |
| Remove Wrinkles | | | takes every wrinkle away |
| View > Cloth Grid | on | on, off | shows the grid |
| View > Color | green, RGB 24 170 90 | six colours or any | the grid's colour |
| View > Checkerboard | 100 % | 0 to 100 % | strength of an empty cloth's checkerboard |

The View settings belong to the program, not to the drawing.

## Pointer and keys

- Pick or Shape tool: drag the set square just outside a corner to slide that
  corner along the outline. It lies off the frame's nodes, which stay free.
- Shape tool: drag an inner grid point to pull the cloth there. Drag a
  wrinkle's round handle to move it, click it to set its width and strength,
  double-click it to take it away.
- Ctrl+click on a cloth picks the object drawn under the pointer, where it is
  drawn, one level further in at each click. The contents are not taken out
  flat: an object dragged on a cloth bends as it goes, and the drag is one
  undo step.
- Draw Crease: a click puts a point, a press and drag puts a point and bends
  the crease through it. Double-click, Enter or a right-click finishes the
  crease, Backspace takes the last point back, Esc drops the crease. With no
  crease being drawn, drag a point to move it or a stretch to bend it;
  double-click a bent stretch to make it straight. Alt+click or Alt+drag
  takes creases away.
- Draw Wrinkle: a drag draws a wrinkle. Alt+click or Alt+drag takes wrinkles
  away. Esc, a right-click, a click off the frame or another tool ends it.

## Corners and the surface

- The outline's largest closed part is followed as a line measured by its
  length. Nodes that turn by more than 25 degrees are candidates for the four
  corners (the sharpest 16). The four that enclose the most are chosen, less
  what they lose for leaving one side more bent than the side across from it.
  An outline with fewer than four sharp nodes gets the others from 48 points
  tried along it.
- The surface is a Coons patch over the four sides. With `B`, `R`, `T`, `L`
  the sides measured by length and `P0..P3` the corners from the bottom left
  anticlockwise:

  `S(u, v) = (1 - v) B(u) + v T(u) + (1 - u) L(v) + u R(v)
  - [(1 - u)(1 - v) P0 + u (1 - v) P1 + u v P2 + (1 - u) v P3]`

- A pull moves its grid point by the distance dragged (mm, in the frame's
  space) and is spread between the points by a Catmull-Rom spline each way.
  Points on the edge are never pulled, so the edge stays on the outline.
- Over a rectangle with no pulls the cloth leaves the contents as they are.

## Creases and faces

- A crease runs from the outline to the outline or to another crease. An end
  meets what it stops short of within 4 % of the diagonal of the outline's
  box; an end left inside the cloth, within 10 %. A crease with an end that
  meets nothing splits nothing and shows dashed in red.
- The creases split the cloth into faces. Faces under 0.2 % of the cloth's
  area are left out. Each face chooses its own four corners, the points where
  creases meet counting as candidates from 8 degrees up, and is a Coons patch
  of its own.
- The faces are opened out flat into a net: the largest lies as it is and
  each other one is laid beside a face already laid, along the crease they
  share. The contents are spread over the net, so they run on across creases.
- While Draw Crease is on, the corners of the face under the pointer show as
  small circles. Drag one to slide it along the face's outline; double-click
  it to let the face choose again. A corner on a point of a crease is moved
  with the crease.
- Each face shows a label while Draw Crease is on. A click names the face as a
  side of a box: Front, Back, Top, Bottom, Left Side, Right Side. Suggested
  names show pale with a question mark; Use Suggested Names takes them all.
  A name belongs to one face. With two faces named or more, each named face
  is turned as it stands on the box. One name alone changes nothing.

## Background and Sticker

- A background is spread over the whole cloth and, with creases, printed on
  the net as one sheet: what crosses a cut of the net is cut there.
- A sticker keeps its size and place and folds from the face it lies on onto
  the faces beside it. One larger than its face is printed on the net.
- Each loose object is a sticker of its own, so tiles that touch can come
  apart on a cloth with creases. Grouped, they bend as one and stay joined.
- The two buttons switch what is picked, or everything on the cloth when the
  cloth itself is selected, one undo step. A background made a sticker goes
  back to the size and place it had.
- Fit Contents on a cloth measures proportions along the cloth, not across
  the frame's box.

## Wrinkles

A wrinkle draws the contents near its line in toward it. Across a long
straight wrinkle of width `w` and strength `k`, a point at distance `d` moves

`d * k * exp(-d^2 / w^2)`

toward the line. `k` stays at or below 0.9, so no point passes another. The
pull fades out over the first and last fifth of the line and near the cloth's
edge, which stays on the outline.

## What lies on a cloth

Curves, text, groups, pictures, symbols and other clip frames bend. Fountain
and mesh fills and patterns go with their object and run on over a crease.
What an object's own effects make is worked out first and bent with it.

Known limits:

- Blurs and shadows drawn from the object are drawn face by face, so they
  stop at a crease. A drop shadow's offset is not bent.
- Procedural fills stay aligned to the page. Turn the object into a picture
  first to bend them.
- A sticker laid over the point where three faces of a box meet cannot lie
  flat on all three: the part in the opening of the net is trimmed.
- The perspective is the one the outline draws. The cloth does not work out a
  camera, and spacing along a side is even by length.

## Saved

In `.tdraw` as `Effect::Cloth { cols, rows, moves, corners, wrinkles,
creases, faces, face_corners, backgrounds }` on the clip frame. All but
`cols` and `rows` are left out when empty. Corners, wrinkles and creases are
given across and up the frame's box (0 to 1), so they follow the frame when it
is scaled.

Other formats get what the cloth draws. In SVG each face is a group with a
clip path of its own. A picture on a cloth is written whole, not cut to what
its frame shows as in other clip frames: bent, the part outside the frame
while flat may show.

As with any clip frame, a merge mode on an object inside is blended only
with what is in the frame when a browser draws the SVG.

## Checks

- Given a new copy of the program, then the cloth has no controls and a
  drawing that holds one shows it bent
  (`cloth_edit::tests::with_its_option_off_a_cloth_shows_bent_and_has_no_controls`,
  `clip_bar::tests::the_bar_shows_the_cloth_only_with_its_option_on`,
  `menus::empty_context_submenu_tests::create_cloth_is_in_the_menu_only_with_its_option_on`).
- Given a group, also one inside another, then each point of its objects lands
  where the cloth takes it, as without the group
  (`cloth::tests::a_group_on_the_cloth_bends_point_by_point`).
- Given objects dragged over a clip frame, then a cloth shows its outline and
  any other clip frame the tint it always had
  (`canvas::tests::a_drop_tints_an_ordinary_frame_and_outlines_a_cloth`).
- Given a rectangle with no pulls, when a design is laid on it, then nothing
  moves (`cloth::tests::a_flat_cloth_leaves_the_contents_as_they_are`).
- Given a frame with a curved side, then the contents' edge lies on it
  (`cloth::tests::the_cloth_edge_follows_the_outline`), also with wrinkles
  (`cloth::tests::wrinkles_leave_the_cloth_edge_on_the_outline`).
- Given a frame changed after the cloth was put on, then the contents follow
  (`cloth::tests::the_cloth_follows_the_frame_when_it_changes`).
- Given a pull, when the grid is made finer, then the shape stays
  (`cloth::tests::a_finer_grid_keeps_the_pulls`).
- Given a fountain fill across a crease, then it runs on over it
  (`cloth::tests::a_fountain_runs_on_over_a_crease`).
- Given three creases meeting at a corner, then the faces open into the box's
  net (`cloth_faces::tests::a_box_seen_from_a_corner_opens_into_its_net`).
- Given named faces, then a sticker folds onto each face beside its own
  (`cloth_faces::tests::named_faces_turn_as_on_the_box_and_a_sticker_folds_onto_each_face_beside_its_own`).
- Given a box seen from low down, then each face finds its own corners
  (`cloth_faces::tests::each_face_of_a_box_seen_from_low_down_finds_its_own_corners`).
- Given a background made a sticker and back, then each is one undo step and
  the size comes back
  (`cloth_edit::tests::background_and_sticker_switch_live`).
- Given a photo dragged on a cloth, then it is bent at the screen's
  resolution while the drag lasts, and whole, with all its pixels, on the
  page and in files
  (`bitmap_warp::tests::a_draft_bends_fewer_pixels_and_never_reaches_the_page`).
- Given an object dragged on a cloth, then it bends as it goes and the drag is
  one undo step
  (`cloth_edit::tests::an_object_on_a_cloth_bends_as_it_is_dragged`).
- Given a creased cloth saved as SVG, then each face has its own clip path
  (`svg::tests::each_face_of_a_cloth_has_its_own_clip_path`).
- Given a picture larger than its frame, then SVG and PDF keep all of it on a
  cloth (`picture_crop::tests::a_picture_on_a_cloth_is_not_trimmed`).
- Given letters laid past an edge, then nothing of them is left flat on it
  (`cloth::tests::letters_past_an_edge_are_not_left_flat_on_it`).
- Given outlines gathered on a line, then they are joined in a moment
  (`shaping::tests::contours_gathered_on_a_line_are_joined_quickly`).
