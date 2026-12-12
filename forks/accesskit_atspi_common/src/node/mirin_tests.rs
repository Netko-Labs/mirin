// mirin: the actions and states mirin added to what AT-SPI hears of a node.

use accesskit::{Action, Invalid, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
use accesskit_consumer::Tree;
use atspi_common::State;

use super::NodeWrapper;

fn tree(slider: Node) -> Tree {
    let mut window = Node::new(Role::Window);
    window.set_children(vec![NodeId(1)]);
    Tree::new(
        TreeUpdate {
            nodes: vec![(NodeId(0), window), (NodeId(1), slider)],
            tree: Some(TreeInfo::new(NodeId(0))),
            tree_id: TreeId::ROOT,
            focus: NodeId(0),
        },
        true,
    )
}

#[test]
fn a_value_that_steps_takes_increment_and_decrement() {
    let mut slider = Node::new(Role::Slider);
    slider.set_label("Volume");
    slider.set_numeric_value(40.0);
    slider.add_action(Action::Increment);
    slider.add_action(Action::Decrement);
    let tree = tree(slider);
    let node = tree.state().root().children().next().expect("the slider");
    let wrapper = NodeWrapper(&node);
    let names: Vec<_> = (0..wrapper.n_actions())
        .map(|index| wrapper.get_action_name(index))
        .collect();
    assert_eq!(names, ["increment", "decrement"]);
    assert_eq!(wrapper.action_at(1), Some(Action::Decrement));
    assert!(!wrapper.state(true).contains(State::InvalidEntry));
}

#[test]
fn an_invalid_entry_says_so() {
    let mut field = Node::new(Role::TextInput);
    field.set_label("Mail");
    field.set_invalid(Invalid::True);
    let tree = tree(field);
    let node = tree.state().root().children().next().expect("the field");
    assert!(NodeWrapper(&node).state(true).contains(State::InvalidEntry));
}
